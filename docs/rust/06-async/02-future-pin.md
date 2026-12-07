# 6.2 `Future`、`Waker` 与 `Pin` 机制

> **对应原书**：Ch 17.5（A Closer Look at the Traits for Async）

**核心结论**：[6.1](/rust/06-async/01-async-model) 展示了编译器如何把 `async fn` 变成无栈 `enum` 状态机。要让这台状态机在**无 GC、运行时可插拔、绝对内存安全**的前提下运转，Rust 在标准库 `core` 中设计了三个严丝合缝的齿轮：**`Future::poll`（驱动与取消）**、**`Waker`（跨运行时唤醒契约）** 与 **`Pin<P>` / `Unpin`（自引用内存锁）**。

---

## 一、齿轮一：`Future::poll` —— 为什么选 Pull（拉取）模型？

标准库 `core::future::Future` 的完整定义极其精炼：

```rust
use std::pin::Pin;
use std::task::{Context, Poll};

pub trait Future {
    type Output;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output>;
}

pub enum Poll<T> {
    Ready(T), // 已完成，交出结果
    Pending,  // 未就绪（如遇 EAGAIN），已登记唤醒，先交还线程
}
```

与 JavaScript `Promise` 的 **Push（推送/急切执行）模型**截然不同，Rust 选择了 **Pull（拉取/惰性求值）模型**：

| 对比维度 | JS `Promise`（Push 模型） | Rust `Future`（Pull 模型） |
|---|---|---|
| **调用瞬间** | 急切执行，立刻发起副作用 | **完全惰性**：仅构造状态机，不 `await` 或 `spawn` 一行不跑（编译器报 `unused_must_use`） |
| **组合链开销** | 每链一步 `.then()` 均需堆分配回调与 Promise | 外层状态机把内层 `Future` 平铺嵌作字段，**零中间堆分配** |
| **任务取消** | 需全链路透传 `AbortController` | **零成本取消**：不再 `poll` 并直接 `drop(fut)`，RAII 自动清理所有内部资源 |

> **硬契约**：一旦 `poll` 返回 `Poll::Ready(v)`，调用方**严禁再次 `poll`**（绝大多数状态机二次 `poll` 会直接 `panic!`）。

---

## 二、齿轮二：`Waker` 与 `Context` —— 运行时可插拔的唤醒凭证

如果 `poll()` 返回 `Pending` 后，Executor 在 `loop` 里盲目反复重试 `poll()`，CPU 就会 100% 空转。`cx: &mut Context<'_>` 里装着唯一核心字段 **`Waker`**（通过 `cx.waker()` 获取），它把 OS 的 `epoll_wait` 事件精准接回了状态机：

1. Executor 首次 `poll` 时，把一张绑定了当前 `Task` 的**“回城券” `Waker`** 装进 `cx` 传下去；
2. 业务层嵌套 Future 一路透传 `cx`，直到最底层的**叶子 Future**（如 `TcpStream::read`）；
3. 叶子遇 `EAGAIN` 时，将 `cx.waker().clone()` 存进 Reactor 中与该 `fd`（Token）对应的槽位，然后返回 `Poll::Pending`；
4. 数据到达网卡 → `epoll_wait` 醒来带回 Token → Reactor 查表取出 `Waker` 并调用 **`waker.wake()`** → 将对应 `Task` 重新塞回 Executor 就绪队列等待再次 `poll()`。

### 为什么标准库要把这个内部机制暴露成公开类型？业务层会用吗？

- **存在意义**：`Future` 定义在无运行时的 `core` 库里，而 `epoll` 与调度队列住在第三方库（`tokio`、`smol`、`embassy`）里。`Waker` 本质是一个手写的类型擦除胖指针（`RawWaker = data_ptr + vtable_ptr`），它是标准库留给所有运行时的**统一唤醒插槽**——正因如此，`reqwest`、`sqlx` 等生态库写出的 `Future` 才能跨运行时通用。
- **业务层边界**：**99% 的业务代码绝不会直接碰 `Waker`**（全由 `async/await` 自动透传）；只有手写底层叶子 `Future`（封装 C 异步回调、自定义定时器/通道、嵌入式中断驱动）时才需要保存 `cx.waker().clone()` 并在就绪时调用 `.wake()`。
- **防永久卡死铁律**：任何手写 `poll()` 在返回 `Poll::Pending` 之前，**必须**把 `Waker` 交给某个外部事件源；漏登记 `Waker` 就返 `Pending`，该任务会永远沉睡在内存里。

---

## 三、齿轮三：`Pin<P>` 与 `Unpin` —— 守住自引用状态机的内存安全

`Future::poll` 的第一个参数不是 `&mut self`，而是 **`self: Pin<&mut Self>`**。这是 Rust 异步最反直觉的签名，但拆穿后逻辑完全闭环。

### 1. 跨 `.await` 借用局部变量 = 自引用结构体

```rust
async fn read_header(fd: Fd) {
    let mut buf = [0u8; 64];         // 状态机字段 1
    let slice = &mut buf[..16];      // 状态机字段 2：存着指向字段 1 的绝对内存地址！
    async_read(fd, slice).await;     // 挂起点：buf 与 slice 必须同时留在状态机里
    println!("{slice:?}");
}
```

- **首次 `poll` 之前**：状态机停在 `Start`，`slice` 还没生成，随便 Move（搬家）完全安全。
- **进入 `Pending` 之后**：假设 `fut` 住在地址 `0x1000`，内部 `slice` 存的值就是 `0x1000`。Rust 的 Move 只是纯字节 `memcpy`，绝不改写指针——如果此时允许把 `fut` 搬家到 `0x2000`，新状态机里的 `slice` 仍指向已失效的旧地址 `0x1000`，下次 `poll` 写入网络数据就会触发 **悬垂指针 UB**！

### 2. 写 `.await` 时卡在当前行，哪来的机会“搬家”？

在普通 `foo().await` 里，`.await` 会吃掉所有权并在内部自动固定它，你确实没机会写 `let fut2 = fut`。真正触发 `Pending` 期间搬家的，是把 `Future` 当变量存起来分次 `poll` 的场景：

1. **`loop` + `select!` 复用同一个 Future**：第 1 轮定时器先响，`fut` 处于 `Pending` 且仍活在局部变量里，若无 `Pin` 随时可被 `let fut2 = fut` 或 `mem::swap` 移走；
2. **容器扩容偷偷搬家（最隐蔽）**：若把未固定的 Future 放进 `Vec`（如 `join_all(vec![fut1, fut2])`），首次 `poll` 后一旦 `Vec::push` 触发 2 倍扩容，旧堆块整体 `memcpy` 到新地址，你一行赋值没写但 `fut1` 已经悬垂；
3. **调度器持有 `&mut F`**：只要安全代码拿到普通 `&mut F`，就能用 `std::mem::replace` 把里面的值偷梁换柱移走。

### 3. `Pin<P>` 与 `Unpin` 如何协作？

`Pin<P>` 是零运行期开销的编译期包装器，只包裹指针类型（`&mut T`、`Box<T>`、`Rc<T>`）。被 `Pin` 包住后，**安全代码无法拿到裸 `&mut T`**，从而彻底堵死 `mem::swap` / `mem::replace` 与搬家路径——**注意：`Pin<Box<F>>` 钉死的是堆上的 `F` 本体，栈上那个 8/16 字节的 `Box` 指针依然可以自由 Move 或放进 `Vec`！**

- **`Unpin`（默认 Auto Trait）**：99% 的普通类型（`i32`、`String`、`Vec<T>`、无自引用的手写 `Future`）默认自动实现 `Unpin`，表示“移动我绝对安全”，套 `Pin` 后依然允许安全取 `&mut T`。
- **`!Unpin`（特例）**：编译器生成的 `async` 状态机默认都是 `!Unpin`（含潜在自引用）。
- **实战两种固定写法**（遇到报错 `E0277: ... cannot be unpinned` 时）：
  - **栈固定（零堆分配，限当前作用域）**：`let mut fut = std::pin::pin!(my_async());`（适合 `loop { select! { _ = &mut fut => ... } }`）。
  - **堆固定（可跨函数返回、可放进 `Vec`）**：`let fut: Pin<Box<dyn Future<Output = ()>>> = Box::pin(my_async());`。

---

## 四、配套实验

亲手写一个不依赖 Tokio 的极简 `TimerFuture` 与 40 行 Executor，肉眼验证 `poll → Pending → Waker::wake → Ready` 全闭环：

```bash
cd labs/async-rust
cargo run --bin lab1_mini_future_executor
```
