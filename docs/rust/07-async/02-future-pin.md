# 6.2 运行时发动机、`Waker` 与 `Pin`

> **对应原书**：Ch 17.1, 17.5（Futures & Async Syntax、A Closer Look at the Traits for Async）

**核心结论**：[7.1](/rust/07-async/01-async-model) 展示了编译器如何把 `async fn` 静态翻译成无栈 `enum` 状态机，但状态机本身不会自己运转。要让它在**无 GC、运行时可插拔、绝对内存安全**的前提下跑起来，需要三块严丝合缝的底层机制：**运行时发动机与 Pull 模型（谁来驱动、怎么取消）**、**`Waker`（与具体异步运行时解耦的唤醒契约）**，以及 **`Pin<P>` / `Unpin`（自引用内存锁）**。

---

## 一、运行时发动机与 Pull 模型

### 1. 已经编译成状态机了，为什么还需要 Tokio 运行时？

这是一个极高频的误解。Rust 语言核心只是**“不内置”**运行时，而不是**“不需要”**运行时：

- **编译器（`rustc`）负责造车**：把 `async fn` 翻译成实现 `Future` 的状态机 `enum`，但车停在 `Start` 状态，不会自己跑；
- **异步运行时（如 `tokio`、`smol`、`embassy`）负责当司机 + 发动机**：提供启动点火入口、维护就绪任务队列（Executor）、调用 `epoll`/`kqueue` 监听 I/O（Reactor）并管理定时器。

把 [7.1](/rust/07-async/01-async-model) 的状态机和 [Linux 03](/linux/03-io-multiplexing) 的 `epoll_wait` 接起来，就是一个最小运行时的核心循环：

```rust
// 概念伪代码：Ignition（点火）+ Executor（调度）+ Reactor（epoll）完整闭环
struct Runtime {
    ready_queue: VecDeque<Task>,     // Executor：就绪状态机队列
    epfd: Fd,                        // Reactor：内核 epoll 实例
    waker_table: HashMap<Fd, Waker>, // fd -> 唤醒凭证 Waker
}

fn block_on(rt: &mut Runtime, root_fut: impl Future) {
    // 1. 点火：把初始停在 Start 的根状态机塞进就绪队列
    rt.ready_queue.push_back(Task::new(root_fut));

    loop {
        // 2. 推进就绪任务：逐个弹出并 poll，返 Pending 的叶子已自行登记进 epoll
        while let Some(mut task) = rt.ready_queue.pop_front() {
            let waker = make_waker(task.id, &rt.ready_queue);
            if let Poll::Ready(val) = task.poll(waker) {
                /* 任务完成，回收状态机 */
            }
        }
        // 3. 暂时无活可干 -> 调 OS epoll_wait 休眠（0% CPU）
        let ready_fds = epoll_wait(rt.epfd);
        // 4. 网卡数据到达唤醒线程 -> 查表调 waker.wake()，把对应 Task 塞回 ready_queue
        for fd in ready_fds {
            if let Some(w) = rt.waker_table.remove(&fd) {
                w.wake();
            }
        }
    }
}
```

真实生产级的 **Tokio** 正是这套骨架的工业实现：

- **`#[tokio::main]` 不是语言魔法**：它是一个过程宏，把 `async fn main()` 展开为普通同步 `fn main()`，内部构建 `tokio::runtime::Runtime` 并调用 `rt.block_on(...)` 点火。
- **异步 ≠ 单线程**：Tokio 默认的 `multi_thread` 运行时采用 **M:N 模型**，核心异步工作线程池默认启动 **= CPU 核数**条 OS 线程，通过 **Work-Stealing** 把海量异步任务分摊到多核上真正并行 `poll()`（另配有独立的 `spawn_blocking` 阻塞隔离池；若只需单线程事件循环，可切为 `current_thread` 模式）。
- **I/O Reactor 与时间轮**：底层通过 **`mio`** 抹平 Linux `epoll` / macOS `kqueue` / Windows `IOCP` 差异，并内置分层时间轮高效管理海量定时任务。

### 2. Pull（拉取）模型：`let a = handle();` 与 `a.await` 到底变成了什么？

Rust 的 `Future` 采用 **Pull（拉取/惰性求值）模型**——除非外部显式推动 `poll()`，否则状态机绝对纹丝不动。拆开业务里最常见的两行代码就能看清本质：

```rust
// 业务代码
let a = handle(client_fd, db_fd); // 第 1 行
let ans = a.await;                // 第 2 行
```

1. **第 1 行 `let a = handle(...)` 做了什么？**
   它**一行网络或业务代码都不会执行**，等价于直接构造了一个停在初始态的普通枚举值：
   ```rust
   // 概念等价伪代码
   let a = HandleFuture::Start { client_fd, db_fd };
   ```
   如果后续既不 `.await` 也不 `tokio::spawn(a)`，这个变量离开作用域时会被静默丢弃（编译器会发出 `unused_must_use` 警告提醒）。

2. **第 2 行 `a.await` 做了什么？**
   `.await` 不是自己原地死等 `a` 跑完，而是编译器指令：**把 `a` 嵌入当前外层状态机的枚举字段中，等运行时来 `poll` 外层时，顺手把 `cx` 透传下去 `poll(a)`**：
   ```rust
   // 概念等价伪代码（外层 Future::poll 内部）
   loop {
       match unsafe { Pin::new_unchecked(&mut a) }.poll(cx) {
           Poll::Ready(val) => break val,      // 拿到结果，继续往下执行
           Poll::Pending => return Poll::Pending, // 立刻向上冒泡交还线程，等下次唤醒
       }
   }
   ```

**Pull 模型的两大核心红利**：
- **零中间堆分配**：嵌套调用的 `Future` 逐层平铺进外层 `enum`，整条调用链合并为单块紧凑内存，无需为每一步异步链单独在堆上分配对象与回调闭包。
- **零成本取消**：想取消一个正在等待的 `Future`，只需**停止 `poll` 它并直接 `Drop`**——状态机析构时，当前挂起点持有的 Socket、文件句柄、锁守卫全部按 RAII 自动清理，无需额外透传取消信号。

> **硬契约**：一旦 `poll` 返回 `Poll::Ready(v)`，调用方**严禁再次 `poll`**（绝大多数状态机二次 `poll` 会直接 `panic!`）。

---

## 二、`Waker` 与 `Context` —— 与具体异步运行时的解耦契约

如果 `poll()` 返回 `Pending` 后，Executor 在循环里盲目反复 `poll()`，CPU 就会 100% 空转。`cx: &mut Context<'_>` 里装着唯一核心字段 **`Waker`**（通过 `cx.waker()` 获取），它把 Reactor 的就绪事件精准接回了对应的状态机：

1. Executor 首次 `poll` 时，把一张绑定了当前 `Task` 的**唤醒凭证 `Waker`** 装进 `cx` 传下去；
2. 所有上层业务 `async fn` 一路原样透传 `cx`，直到最底层的**叶子 Future**（如 `TcpStream::read`、`sleep`）；
3. 叶子遇 `EAGAIN` 时，调用 `cx.waker().clone()` 存进 Reactor 中与该 `fd` 对应的槽位，然后返回 `Poll::Pending`；
4. 数据到达网卡 → `epoll_wait` 醒来 → Reactor 查表取出 `Waker` 并调用 **`waker.wake()`** → 将对应 `Task` 重新塞回 Executor 的 `ready_queue` 等待再次 `poll()`。

### 为什么标准库要把内部唤醒机制暴露成公开类型？

这里必须分清两层不同的解耦：
- **与 OS 平台解耦**（抹平 `epoll` / `kqueue` / `IOCP`）：由底层库 **`mio`** 负责；
- **与具体异步运行时解耦**：这才是 **`Waker` 存在的核心使命**。`Future` Trait 定义在无运行时的标准库 `core` 里，而调度队列住在 `tokio`、`smol`、`embassy` 等第三方运行时里。`Waker` 底层是一个手写的类型擦除胖指针（`RawWaker = data_ptr + vtable_ptr`），为所有运行时提供统一的唤醒插槽——正因如此，生态库（如 `reqwest`、`sqlx`）写出的 `Future` 才能做到一套代码跨运行时通用。

**业务层边界与铁律**：
- **99% 的业务代码绝不会直接碰 `Waker`**（全由 `async/await` 自动透传）；只有手写底层叶子 `Future`（封装 C 异步回调、自定义定时器/通道、嵌入式硬件中断驱动）时才需要保存 `cx.waker().clone()` 并在就绪时调用 `.wake()`。
- **防永久卡死铁律**：任何手写 `poll()` 在返回 `Poll::Pending` 之前，**必须**确保已把 `Waker` 登记到某个外部事件源；漏登记就返回 `Pending`，该任务会永远沉睡在内存中。

---

## 三、`Pin<P>` 与 `Unpin` —— 守住自引用状态机的内存安全

`Future::poll` 的第一个参数不是 `&mut self`，而是 **`self: Pin<&mut Self>`**。这是 Rust 异步最反直觉的签名，但从内存拓扑拆开后逻辑完全闭环。

### 1. 跨 `.await` 借用局部变量 = 自引用结构体

```rust
async fn read_header(fd: Fd) {
    let mut buf = [0u8; 64];         // 状态机字段 1
    let slice = &mut buf[..16];      // 状态机字段 2：存着指向字段 1 的绝对内存地址
    async_read(fd, slice).await;     // 挂起点：buf 与 slice 必须同时留在状态机里
    println!("{slice:?}");
}
```

- **首次 `poll` 之前**：状态机停在 `Start`，`slice` 尚未生成，随便 Move（搬家）完全安全。
- **进入 `Pending` 之后**：假设状态机住在地址 `0x1000`，内部 `slice` 存的地址就是 `0x1000`。Rust 的 Move 是纯字节 `memcpy`，绝不自动修正内部指针——如果此时把状态机搬家到 `0x2000`，新状态机里的 `slice` 仍指向已失效的旧地址 `0x1000`，下次 `poll` 写入网络数据就会触发 **悬垂指针 UB**。

### 2. 写 `.await` 时卡在当前行，哪来的机会“搬家”？

在普通的 `foo().await` 里，`.await` 会当场接管所有权并在内部自动固定它，你确实没有机会写 `let fut2 = fut`。真正会在 `Pending` 期间触发搬家的，是把 `Future` 当作变量存起来分多次 `poll` 的 3 类真实场景：

1. **`loop` + `select!` 复用同一个 `Future`**：第 1 轮被心跳定时器打断时，`fut` 已处于 `Pending` 且仍活在局部变量里；若无 `Pin`，代码随时可以 `let fut2 = fut` 或 `mem::swap` 把它移走。
2. **容器扩容偷偷搬家（最隐蔽）**：若把未固定的 `Future` 直接放进 `Vec`，首次 `poll` 后一旦 `Vec::push` 触发 2 倍扩容，旧堆块整体 `memcpy` 到新地址——你一行赋值没写，但状态机已经悄悄悬垂。
3. **调度器持有普通 `&mut F`**：在安全 Rust 里，只要能拿到 `&mut F`，就可以用 `std::mem::replace` 把里面的值偷梁换柱移走。

### 3. `Pin<P>` 与 `Unpin` 如何协作？

`Pin<P>` 是零运行期开销的编译期包装器，只包裹指针类型（`&mut T`、`Box<T>`、`Rc<T>`）。被 `Pin` 包住后，**安全代码无法拿到裸 `&mut T`**，从而彻底堵死 `mem::swap` / `mem::replace` 与搬家路径。

> **关键区分**：`Pin<Box<F>>` 钉死的是**堆上的 `F` 本体**；栈上那个 8/16 字节的 `Box` 指针本身依然可以自由 Move、跨函数返回或放进 `Vec`（扩容时只搬运栈上的指针，堆上 `F` 地址丝毫不动）。

- **`Unpin`（默认 Auto Trait）**：99% 的普通类型（`i32`、`String`、`Vec<T>`、无自引用的手写 `Future`）默认自动实现 `Unpin`，表示“移动我绝对安全”，套 `Pin` 后依然允许安全取 `&mut T`。
- **`!Unpin`（特例）**：编译器生成的 `async` 状态机默认都是 `!Unpin`（含潜在自引用）。
- **实战两种固定写法**（遇到报错 `E0277: ... cannot be unpinned` 时）：
  - **栈固定（零堆分配，限当前作用域）**：`let mut fut = std::pin::pin!(my_async());`（或在 Tokio 中使用 `tokio::pin!(fut)`，适合 `loop { select! { _ = &mut fut => ... } }`）。
  - **堆固定（可跨函数返回、可放进 `Vec`）**：`let fut: Pin<Box<dyn Future<Output = ()>>> = Box::pin(my_async());`。

---

> 到这里，Rust 异步的全部底层机理（状态机脱糖、运行时发动机、Pull 模型、`Waker` 与 `Pin`）已经彻底闭环。下一篇 [7.3 Tokio 基础用法、异步通道与流](/rust/07-async/03-tokio-runtime) 全部转向真实生产工具箱与实战排雷。
