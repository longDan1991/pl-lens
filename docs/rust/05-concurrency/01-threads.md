# 5.1 线程模型与通道

> **对应原书**：Ch 16.1–16.2、Ch 16.4（Threads、Message Passing、`Send`/`Sync`）

**核心结论**：Rust 语言核心里**没有内置线程调度器，也没有 `go` / `synchronized` 关键字**。所谓的“无畏并发（Fearless Concurrency）”，本质上是把第 4 章的所有权、借用规则与两个标记 Trait（`Send` / `Sync`）延伸到多线程边界——在**编译期 100% 消灭数据竞争（Data Race）**。

---

## 一、设计哲学与线程模型

### 1. 并发是库，不是语言特权

操作系统线程（`std::thread`）、通道（`std::sync::mpsc`）、锁与原子类型全部在标准库或第三方 Crate 中实现；编译器只负责执行所有权、`Send`/`Sync` 与生命周期检查。

看清“无畏并发”的红线：
- **编译期 100% 消灭数据竞争（Data Race）**：两个线程并发访问同一内存地址、至少一个是写、且没有同步手段 → **绝不可能通过编译**。
- **编译期不消灭逻辑竞态（Race Condition）与死锁（Deadlock）**：执行时序导致的业务错乱、以及 AB-BA 互相持锁等待，不会触发未定义行为（UB），仍需靠架构与加锁规范规避。

### 2. 1:1 OS 线程模型与历史取舍

“X:Y 线程模型”描述语言级执行单元与操作系统内核线程的映射比例：

| 模型 | 映射关系 | 特点与代表 |
|---|---|---|
| **1:1** | 1 语言线程 = 1 OS 线程 | 零运行时、原生多核、C FFI 零切栈；单线程栈大（默认约 2–8 MB）。代表：Rust `std::thread`、C/C++ |
| **M:1** | M 用户态任务 → 1 OS 线程 | 切换极快（纳秒级）、零锁；无法利用多核，阻塞调用会拖死整进程。代表：Node.js、Python `asyncio` |
| **M:N** | M 轻量任务 → N OS 线程 | 兼顾百万并发与多核；需内置调度器与网络轮询器。代表：Go `goroutine`、Rust `tokio` |

Rust 1.0 之前曾内置过 M:N 绿色线程（`libgreen`），但在 1.0 发布前被彻底移除——作为系统级语言，Rust 拒绝让 CLI、嵌入式和 FFI 程序背负隐性运行时税。因此标准库坚持 **1:1 零运行时线程**，高并发 I/O 则交由第 6 章的**无栈 `Future` + 生态 M:N 运行时（如 `tokio`）**按需插拔。

> OS 内核如何划分进程/线程、如何调度与执行上下文切换，详见 [Linux 02：进程、线程与调度器](/linux/02-process-thread-scheduler)。

---

## 二、`thread::spawn`、`thread::scope` 与闭包 `move`

### 1. `thread::spawn` 与 `move` 闭包的底层脱糖

```rust
use std::thread;

let data = vec![1, 2, 3];
let handle = thread::spawn(move || {
    println!("worker got: {data:?}");
    data.iter().sum::<i32>()
});

let total = handle.join().expect("worker panicked");
```

写到这里，初学者常会产生两个直觉疑问：

- **`move ||` 内部没有新变量在接，所有权到底移到哪去了？**
  Rust 里**每个闭包（无论是否写 `move`）都会被编译器脱糖成一个匿名结构体**。不写 `move` 时，编译器按“最小权限原则”生成借用字段（只读生成 `&'a T`、修改生成 `&'a mut T`、消费才生成 `T`）；加上 `move` 后，编译器强制将闭包内用到的外层变量**按值装进这个匿名结构体的隐藏字段**。因此非 `Copy` 变量（`Vec`、`String`）移入后外层立刻失效（`E0382`），而 `Copy` 变量（`i32`、函数指针 `fn()`）只是按位拷贝，外层照常可用（普通 `fn` 函数位于只读 `.text` 段，根本不被捕获；只有捕获了非 `Copy` 状态的闭包变量才会在 `move` 后失效）。
- **堆数据又不会重新分配，Move 到底有什么关系？**
  Move 确实零堆拷贝（只搬运栈上 24B 控制头），但它转移的是**唯一的 `drop` 释放权与写入权**。如果不剥夺外层使用权，主线程与子线程就会各自 `drop` 引发 Double Free、或主线程先退出释放导致子线程 Use-After-Free。若内外都需要访问同一份数据，应先用 `Arc::clone(&data)` 复制一个轻量句柄再 `move` 给子线程。

### 2. `thread::scope`：零拷贝借用当前栈帧

`thread::spawn` 的签名要求 `F: Send + 'static`——因为编译器无法保证子线程在当前函数退出前结束（哪怕中途提前 `return` 或 `panic`），所以禁止闭包里装任何短命借用。

如果你只是做 **fork-join 并行计算**（把当前函数里的数据分片算完再汇总），Rust 1.63+ 提供的 **`std::thread::scope`** 能在离开作用域前**强制自动 `join` 所有子线程**，从而放行子线程零拷贝借用外层栈数据：

```rust
use std::thread;

let data: Vec<u64> = (1..=1000).collect();
let sum: u64 = thread::scope(|s| {
    let mut handles = Vec::new();
    for chunk in data.chunks(250) {
        // chunk 本身就是 &[u64] 借用，直接跨线程读取，零 Arc、零 clone
        handles.push(s.spawn(move || chunk.iter().sum::<u64>()));
    }
    handles.into_iter().map(|h| h.join().unwrap()).sum()
});
```

这段代码里藏着**两道缺一不可的防线**：
1. **`for` 循环里为什么能多次 `move` `chunk`，且必须写 `move`？**
   每轮循环都会新建一个独立的局部变量 `chunk`（所以从未对同一变量 Move 两次）。如果不写 `move`，闭包会借用单轮循环栈槽位（`&&[u64]`），本轮 `}` 结束时槽位销毁即报 `E0373`；写了 `move`，闭包把 16B 切片胖指针 `&'env [u64]` 直接搬进结构体，脱开对循环变量的依赖。
2. **既然 `chunk` 已经 `move` 进闭包了，为什么换成 `thread::spawn` 还是不行？**
   `chunk` 只是一张指向外层 `data` 的借条，把借条搬进子线程**留不住外层的 `data` 本体**。只有 `thread::scope` 保证“房东 `data` 拆房子前，所有子线程必须退房（自动 `join`）”，编译器才敢放行。

> **选型铁律**：fork-join 短期并行优先 `thread::scope`（数据并行迭代直接用 `rayon`，见 [5.3](/rust/05-concurrency/03-concurrency-crates)）；长期后台守护线程用 `thread::spawn`。

---

## 三、消息传递：`mpsc` 通道与背压

### 1. 通用原理与 `channel` vs `sync_channel`

剥离性能优化细节，所有进程内通道（Rust `mpsc`、Go `chan`、Java `BlockingQueue`）的通用原理只有三件事：
1. **堆上共享缓冲空间**：`tx`（`Sender`）和 `rx`（`Receiver`）表面是两个独立变量，底层共同持有指向堆上同一块 `Channel<T>` 共享内存的指针（权限隔离：前者只发可 `clone`，后者只收不可 `clone`）。
2. **原子操作协调顺序**：多生产者通过原子游标抢占槽位，写完数据后才标记可读（Rust 1.67+ 底层采用 `crossbeam-channel` 的无锁环形队列引擎）。
3. **OS 挂起与唤醒**：队列空（或有界队列满）时，线程通过 Linux `futex` 交出 CPU 休眠（0% CPU，非空转），等对端写入或腾位后再精准唤醒（挂起物理机制见 [Linux 02](/linux/02-process-thread-scheduler)）。

标准库 `std::sync::mpsc`（多生产者、单消费者）提供两种构造方式，核心区别在于**缓冲区有没有容量上限**：

| 构造方式 | 缓冲形态 | `send()` 是否阻塞 | 适用场景 |
|---|---|---|---|
| `mpsc::channel()` | 无界分段队列 | 永不阻塞 | 消息总量已知且有限（生产快过消费时易 OOM） |
| `mpsc::sync_channel(bound)` | 定长数组（上限 `bound` 条） | 队列满时阻塞生产者 | **持续任务流首选**，天然背压限流 |

> **澄清常见误解**：`bound` 限制的是**缓冲区里最多能暂存多少条未读消息**，**不是**限制 `tx.clone()` 的个数。特别地，`sync_channel(0)` 表示零缓冲“汇合通道”——生产者调用 `send()` 会直接阻塞，直到消费者 `recv()` 当面取走。

### 2. 所有权转移、消费循环与优雅停机

```rust
use std::sync::mpsc;
use std::thread;

let (tx, rx) = mpsc::sync_channel::<String>(2);

let tx1 = tx.clone();
thread::spawn(move || {
    let msg = String::from("job-1");
    tx1.send(msg).unwrap(); // 所有权 Move 进通道，发完后本线程再也改不了 msg
});

// 必须释放主线程保留的原始 tx！否则下方 for 循环永久阻塞
drop(tx);

for job in rx {
    println!("processed: {job}");
}
```

- **为什么遍历 `rx` 就是“消费”？** `for job in rx` 是 `IntoIterator` 语法糖，每轮迭代底层调用一次阻塞的 `rx.recv().ok()`——把消息从缓冲区**永久出队、腾出槽位并转移所有权**（若只需非阻塞清空当前积压，用 `rx.try_iter()`）。
- **为什么必须 `drop(tx)`？** 堆上 `Channel<T>` 维护着 `sender_count` 原子计数。缓冲区暂时为空时，`rx` 靠它判断“是继续挂起等新消息，还是彻底退出”。只有当**缓冲区彻底清空且所有 `tx`（含主线程原始 `tx`）全部 `drop` 使计数归零**，`recv()` 才返回 `Err`，`for` 循环干净退出。

> **辨析 Go 名言与分片并行**：“不要通过共享内存来通信，而要通过通信来共享内存”反对的是用散落的锁与共享可变变量协调流程。前面 `thread::scope` + `data.chunks()` 属于**纯只读分片 + 返回值汇总**，无写竞争、无锁，完全不违背这一理念；且通道本身底层也是用共享内存 + 原子操作 + OS 挂起实现的，工程上应按场景选用（任务流水线/背压用通道，只读分片与高频计数直接共享）。

---

## 四、`Send` 与 `Sync`：编译期并发通行证

编译器本身并不硬编码认识 `Rc`、`Arc`、`Mutex`，而是靠 `std::marker` 下的两个零方法标记 Trait——**`Send` 与 `Sync`**——在编译期查证放行（编译器如何通过 `auto trait` 与 `#[lang]` 支持它们，详见 `7.6 标准库与编译器边界`）：

- **`T: Send`（“能快递”）**：类型 `T` 的**所有权可以安全移交（Move）**给另一个线程（`thread::spawn`、`mpsc::send` 要求此证）。
- **`T: Sync`（“能围观”）**：多个线程可以**同时持有 `&T`** 安全访问（`Arc<T>` 跨线程共享、`thread::scope` 借用要求此证）。数学上精确等价于 **`&T: Send`**（能把只读引用快递给别人，自己就允许被多人围观）。

### 自动推导与三大典型反例

业务结构体**无需手写** `impl Send/Sync`：只要所有字段合规就自动发证；只要混入一个违规字段（“一粒老鼠屎”），整个结构体立刻失去通行证并触发 `E0277`：

| 类型 | `Send` | `Sync` | 吊销原因与直觉 |
|---|---|---|---|
| `i32`、`String`、`Vec<T>` | ✅ | ✅ | 拥有独立数据，只读共享无内部可变 |
| `Rc<T>` | ❌ | ❌ | 计数非原子，跨线程 `clone`/`drop` 会导致计数错乱或 Double Free |
| `Cell<T>` / `RefCell<T>` | ✅（若 `T: Send`） | ❌ | **能快递**（整体移走后仍是单线程独占），**不能围观**（多线程 `&RefCell` 并发 `borrow_mut()` 引发 UB） |
| `MutexGuard<'_, T>` | ❌ | ✅（若 `T: Sync`） | OS 互斥锁契约要求“哪个线程加锁，必须由哪个线程解锁” |
| `*const T` / `*mut T` | ❌ | ❌ | 裸指针无安全保证，默认禁跨线程 |
| `Mutex<T>` | ✅（若 `T: Send`） | ✅（若 `T: Send`） | 互斥锁保证同一时刻仅一线程访问内部，可把非 `Sync` 的 `T` 重新“洗白”为 `Sync` |

---

## 五、配套实验与高频报错速查

### 1. 配套实验（`labs/concurrency/`）

```bash
cd labs/concurrency
cargo run --bin lab1_scoped_parallel   # thread::spawn E0597 vs thread::scope 零拷贝分片并行
cargo run --bin lab2_channel_pipeline  # sync_channel(2) 有界背压、所有权转移与 drop(tx) 优雅退出
cargo run --bin lab4_send_sync_matrix  # Send / Sync 编译期静态断言体检（含 4 组 E0277 反例）
```

### 2. 高频报错速查

- **`E0373`（closure may outlive the current function）**：闭包借用了局部或单轮循环变量 → 闭包前加 `move`，必要时配合 `Arc::clone`。
- **`E0597`（borrowed value does not live long enough）**：跨 `thread::spawn` 传了栈上引用 → 改为 `thread::scope`，或移交所有权（`Vec`/`String`/`Arc`）。
- **`E0277`（cannot be sent / shared between threads safely）**：结构体中混入了 `!Send`/`!Sync` 类型 → 按报错定位字段，把 `Rc` 换 `Arc`、`RefCell` 换 `Mutex`/`RwLock`。
- **消费循环卡死不退出**：检查 `for job in rx` 前是否漏掉了主线程手里多余的 `drop(tx)`。
