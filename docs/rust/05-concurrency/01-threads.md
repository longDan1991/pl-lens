# 5.1 多线程并发

> **对应原书**：Ch 16（Fearless Concurrency）

**核心结论**：Rust 语言核心里**没有内置线程调度器，也没有 `synchronized` / `go` 关键字**。所谓的“无畏并发（Fearless Concurrency）”，本质上是把第 4 章的**所有权 + 借用规则**与两个零开销标记 Trait（`Send` / `Sync`）延伸到多线程边界——在**编译期 100% 消灭数据竞争（Data Race）**。

---

## 一、设计哲学：并发是库，不是语言特权

- **机制与策略分离**：操作系统线程（`std::thread`）、通道（`std::sync::mpsc`）、互斥锁（`Mutex`）全部在标准库或第三方 Crate（`rayon`、`crossbeam`、`parking_lot`）中实现；编译器只负责执行 `Send` / `Sync` 与生命周期检查。
- **看清“无畏并发”的红线**（编译期保什么、不保什么）：
  - **编译期 100% 消灭数据竞争（Data Race）**：两个线程并发访问同一内存地址、至少一个是写、且没有同步手段 → **绝不可能通过编译**。
  - **编译期不消灭逻辑竞态（Race Condition）与死锁（Deadlock）**：线程执行先后顺序导致的业务错乱、以及 AB-BA 互相持锁等待，依然属于安全代码（不会导致 UB），需要靠架构设计与加锁规范规避。

---

## 二、线程模型：`thread::spawn` vs `thread::scope`

Rust 标准库采用 **1:1 OS 线程模型**（1 个 Rust 线程 = 1 个操作系统原生线程），零运行时开销。

### 1. `thread::spawn`：独立存活的后台线程

```rust
use std::thread;

let data = vec![1, 2, 3];
let handle = thread::spawn(move || {
    println!("worker got: {data:?}");
    data.iter().sum::<i32>()
});

let total = handle.join().expect("worker panicked");
```

- **为什么必须写 `move` 且要求 `F: 'static`？** 子线程的存活时间在编译期无法保证短于当前函数，因此闭包绝不能借用当前栈帧的局部变量（见 [4.4 `T: 'static`](/rust/04-memory/04-lifetimes#三、t-static-vs-static-t最高频的认知误区)）；必须用 `move` 转移所有权（或传 `Arc<T>`）。
- **主线程退出会直接终止所有未 `join` 的子线程**；`JoinHandle::join()` 返回 `thread::Result<T>`，既拿回返回值，也捕获子线程 `panic`。

### 2. `thread::scope`（Rust 1.63+）：零拷贝借用栈数据

如果你只是想把当前函数里的一块数据切分给多个线程并行算完再汇总，用 `thread::spawn` 会被迫包 `Arc` 或深拷贝。**`thread::scope` 保证在作用域结束前自动 `join` 所有子线程**，因此编译器放行子线程直接借用外层栈帧变量：

```rust
use std::thread;

let data: Vec<u64> = (1..=1000).collect();
let sum: u64 = thread::scope(|s| {
    let mut handles = Vec::new();
    for chunk in data.chunks(250) {
        // 直接借用 &[u64]，零 Arc、零 clone
        handles.push(s.spawn(move || chunk.iter().sum::<u64>()));
    }
    handles.into_iter().map(|h| h.join().unwrap()).sum()
});
```

> **选型铁律**：能用 `thread::scope`（fork-join 并行计算）优先用 `scope`；需要长期驻留后台的守护线程才用 `thread::spawn`。纯数据并行迭代（如并行 `map`/`filter`/`sort`）直接上生态标配 **`rayon`**（把 `.iter()` 改为 `.par_iter()`）。

---

## 三、消息传递：`mpsc` 通道与背压

`std::sync::mpsc`（Multiple Producer, Single Consumer）允许多个发送端（`Sender` 通过 `.clone()` 复制）向单个接收端（`Receiver`）发消息。

```rust
use std::sync::mpsc;
use std::thread;

// 优先选有界通道 sync_channel(bound)：队列满时 send 阻塞生产者，形成自然背压
let (tx, rx) = mpsc::sync_channel::<String>(16);

let tx1 = tx.clone();
thread::spawn(move || {
    let msg = String::from("job-1");
    tx1.send(msg).unwrap(); // msg 所有权被 Move 进通道，发完后本线程不能再改它
});

drop(tx); // 必须释放主线程手里多余的原始 tx，否则下方 for 循环永不退出

for job in rx {
    println!("processed: {job}");
}
```

- **所有权即同步**：`tx.send(val)` 会消费 `val` 的所有权，彻底杜绝“把对象发给消费线程后，生产线程又回头修改”的经典并发 Bug。
- **无界 `channel()` vs 有界 `sync_channel(n)`**：生产慢于消费时，无界队列会悄悄堆满内存直至 OOM；**工程上优先用有界通道制造背压（Backpressure）**。
- **优雅停机铁律**：当所有 `Sender`（包括主线程未用到的原始 `tx`）全部 `Drop` 后，`rx.recv()` 返回 `Err`、`for msg in rx` 自动结束。
- **生态替代**：标准库 `mpsc` 仅支持单消费者且不支持 `select!` 多路复用；需要 MPMC（多生产者多消费者）或高性能通道时，直接换 **`crossbeam-channel`** 或 **`flume`**。

---

## 四、共享状态：`Arc<Mutex<T>>`、锁中毒与无锁原子

与 [4.3 智能指针](/rust/04-memory/03-smart-pointers) 中的单线程组合 `Rc<RefCell<T>>` 完全正交对应：多线程共享可变状态把外层换成 **`Arc`**（原子引用计数）、内层换成 **`Mutex` / `RwLock`**。

### 1. `Mutex<T>` 与 RAII 守卫

与其他语言把“锁对象”和“被保护的数据”分开不同，Rust 的 **`Mutex<T>` 直接包裹住数据 `T`**——不先调用 `.lock()` 拿到守卫 `MutexGuard<'_, T>`，语法上根本碰不到里面的数据。

```rust
use std::sync::{Arc, Mutex};

let counter = Arc::new(Mutex::new(0));
{
    let mut guard = counter.lock().unwrap();
    *guard += 1;
} // guard 离开作用域自动 Drop 并解锁，杜绝忘记 unlock
```

- **缩短临界区**：锁内只做纯内存读写，绝不在持有 `MutexGuard` 时做磁盘/网络 I/O 或调用外部回调；需要提前释放时显式 `drop(guard)`。
- **规避 AB-BA 死锁**：同时需要两把锁（如账户 A 向 B 转账）时，**强制按全局固定顺序加锁**（例如永远先锁 `id` 较小的账户）。

### 2. 锁中毒（Lock Poisoning）

如果某个线程在持有 `MutexGuard` 期间发生 `panic!`，数据可能正处于“改了一半”的损坏状态。`std::sync::Mutex` 会将锁标记为 **Poisoned**，后续线程调 `.lock()` 将收到 `Err(PoisonError)`：

- **默认策略**：直接 `.lock().unwrap()` 让故障快速传播，避免静默使用脏数据；
- **受控恢复**：若确认可以清理/回滚现场，调用 `poisoned.into_inner()` 取回守卫继续处理。

> 第三方库 **`parking_lot::Mutex`** 默认不做锁中毒（直接返回守卫，无 `Result` 解包样板），体积更小、竞争性能通常优于标准库。

### 3. 共享同步原语选型速查

- **`Atomic*`（`AtomicBool`/`AtomicUsize` 等）**：纯标量计数与状态标志，CPU 硬件原子指令无锁执行；常用内存序：**纯计数用 `Ordering::Relaxed`**，跨线程发布/读取配套数据用 **`Release` / `Acquire`**，拿不准一律用最安全的 **`SeqCst`**。
- **`Mutex<T>`**：通用多线程共享可变状态（首选默认）。
- **`RwLock<T>`**：极度读多写少且读临界区非极短时使用（写饥饿风险高于 `Mutex`，短临界区往往不如 `Mutex` 快）。
- **`OnceLock<T>` / `LazyLock<T>`**：线程安全的单次惰性初始化（全局配置、正则）。

---

## 五、`Send` 与 `Sync`：编译期并发防线

这两个定义在 `std::marker` 下的 **Auto Trait**（零方法、由编译器自动推导）构成了 Rust 并发安全的全部基石：

- **`T: Send`**：类型 `T` 的**所有权可以安全转移（Move）到另一个线程**。
- **`T: Sync`**：类型 `T` 可以被**多个线程同时通过不可变引用 `&T` 共享**——精确等价于 **`&T: Send`**。

### 自动推导与常见破坏条件

只要结构体/枚举的**所有字段**都是 `Send`（或 `Sync`），该类型就自动是 `Send`（或 `Sync`）；只要混入以下任意一种类型就会立刻破坏推导：

| 类型 | `Send` | `Sync` | 原因 |
|---|---|---|---|
| `i32`、`String`、`Vec<T>` | ✅ | ✅ | 拥有独立数据，只读共享无内部可变 |
| `Rc<T>` | ❌ | ❌ | 引用计数非原子，跨线程增减会数据竞争 |
| `Cell<T>` / `RefCell<T>` | ✅（若 `T: Send`） | ❌ | 可整块 Move 走，但内部无锁可变，不能多线程共享 `&T` |
| `MutexGuard<'_, T>` | ❌ | ✅（若 `T: Sync`） | OS 互斥锁契约要求“哪个线程加锁，必须由哪个线程解锁” |
| `*const T` / `*mut T` | ❌ | ❌ | 裸指针无安全保证，默认禁跨线程（需在 `unsafe impl` 显式承诺） |
| `Mutex<T>` | ✅（若 `T: Send`） | ✅（若 `T: Send`） | **互斥锁能把非 `Sync` 的 `T`（如 `RefCell`）包装成 `Sync`** |

---

## 六、配套实验（Labs）与高频报错速查

### 1. 配套实验（`labs/concurrency/`）

```bash
cd labs/concurrency
cargo run --bin lab1_scoped_parallel        # thread::spawn E0597 vs thread::scope 零拷贝并行聚合
cargo run --bin lab2_channel_pipeline       # sync_channel 有界背压、所有权转移与 drop(tx) 优雅停机
cargo run --bin lab3_mutex_poison_deadlock  # Mutex vs Atomic、锁中毒恢复与固定序防 AB-BA 死锁
cargo run --bin lab4_send_sync_matrix       # Send / Sync 编译期静态断言体检（含 4 组 E0277 反例）
```

### 2. 高频报错速查

- **`E0373`（closure may outlive the current function）**：`thread::spawn` 闭包借用了局部变量 → 闭包前加 `move`，必要时配合 `Arc::clone`。
- **`E0597`（borrowed value does not live long enough）**：跨 `thread::spawn` 传了栈上切片/引用 → 改为 `thread::scope`，或移交所有权（`Vec`/`String`/`Arc`）。
- **`E0277`（`Rc<T>` / `RefCell<T>` cannot be sent/shared between threads safely）**：单线程智能指针越界到多线程 → `Rc` 换 `Arc`，`RefCell` 换 `Mutex` / `RwLock`。
- **程序卡死不退出**：检查 `mpsc` 消费端循环前是否忘了 `drop(tx)`（主线程保留的原始发送端），或是否存在多把锁加锁顺序不一致导致的 AB-BA 死锁。
