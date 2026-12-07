# 6.3 Tokio 运行时、API、通道与流

> **对应原书**：Ch 17.2–17.4、Ch 17.6 + 生产级 [Tokio](https://tokio.rs/) 实战全貌

**核心结论**：编译器把 `async fn` 造出了“车”（无栈状态机），但车不会自己动——**Tokio 就是“司机 + 发动机”**。Rust 语言核心只是不“内置”运行时，跑异步依然必须选定一个运行时（服务端事实标准为 `tokio`，裸机嵌入式常用 `embassy`）。

---

## 一、运行时发动机原理：从简化伪代码到真实 Tokio

### 1. 运行时核心主循环（简化骨架）

把 [6.1](/rust/06-async/01-async-model) 的状态机和 [Linux 03](/linux/03-io-multiplexing) 的 `epoll_wait` 接起来，就是一个最小异步运行时：

```rust
// 概念伪代码：展示 Ignition（点火）+ Executor（调度）+ Reactor（epoll）闭环
struct Runtime {
    ready_queue: VecDeque<Task>,     // Executor：就绪状态机队列
    epfd: Fd,                        // Reactor：内核 epoll 实例
    waker_table: HashMap<Fd, Waker>, // fd -> 回城券 Waker
}

fn block_on(rt: &mut Runtime, root_fut: impl Future) {
    // 1. 点火：把初始停在 Start 的状态机塞进就绪队列
    rt.ready_queue.push_back(Task::new(root_fut));

    loop {
        // 2. 推就绪任务：逐个弹出并 poll，返回 Pending 的已自行登记进 epoll
        while let Some(mut task) = rt.ready_queue.pop_front() {
            let waker = make_waker(task.id, &rt.ready_queue);
            if let Poll::Ready(val) = task.poll(waker) { /* 完成回收 */ }
        }
        // 3. 没活干了 -> 调 OS epoll_wait 休眠（0% CPU）
        let ready_fds = epoll_wait(rt.epfd);
        // 4. 网卡唤醒 -> 查表调 waker.wake()，把对应 Task 塞回 ready_queue
        for fd in ready_fds {
            if let Some(w) = rt.waker_table.remove(&fd) { w.wake(); }
        }
    }
}
```

### 2. 真实 Tokio 的三件套与入口脱糖

- **`#[tokio::main]` 不是语言特性**：它是一个过程宏，把 `async fn main()` 展开成普通 `fn main()`，内部构建 `tokio::runtime::Runtime` 并调用 `rt.block_on(async { ... })` 点火启动。
- **三大子系统**：
  1. **Work-Stealing 多线程 Executor**（默认 `multi_thread`，每核 1 条 OS 线程 + 本地队列，空闲核主动窃取任务；也可切 `current_thread` 单线程模式用于 CLI/测试/WASM）；
  2. **I/O Reactor**：底层封装 **`mio`**（Linux `epoll` / macOS `kqueue` / Windows `IOCP`）；
  3. **时间轮 Timer**：高效管理海量 `sleep` / `timeout` / `interval` 定时器。

---

## 二、Tokio 核心 API 全貌速查

> **官方文档总入口**：[docs.rs/tokio](https://docs.rs/tokio) · [Tokio Official Tutorial](https://tokio.rs/tokio/tutorial) · [GitHub](https://github.com/tokio-rs/tokio)

| 模块 / 能力 | 高频核心 API | 定位与职责 | 官方文档 |
|---|---|---|---|
| **运行时构建** | `#[tokio::main]`、`runtime::Builder`、`Runtime::block_on` | 配置单/多线程池、启动异步世界入口 | [tokio::runtime](https://docs.rs/tokio/latest/tokio/runtime/) |
| **任务调度** | `tokio::spawn`、`JoinHandle`、`task::JoinSet`、`task::spawn_blocking`、`task::yield_now` | 派发独立任务（要求 `Send + 'static`）、动态管理任务集、隔离同步阻塞 | [tokio::task](https://docs.rs/tokio/latest/tokio/task/) |
| **并发编排宏** | `tokio::join!`、`tokio::try_join!`、`tokio::select!`、`tokio::pin!` | 同任务内并发等待全部、遇错短路、多路竞速（输家直接 `Drop`） | [tokio macros](https://docs.rs/tokio/latest/tokio/#macros) |
| **异步网络** | `TcpListener`、`TcpStream`、`UdpSocket`、`UnixStream` | 基于 `mio` 的非阻塞流式网络 I/O | [tokio::net](https://docs.rs/tokio/latest/tokio/net/) |
| **异步 I/O Trait** | `AsyncReadExt`（`read`/`read_exact`）、`AsyncWriteExt`（`write_all`）、`BufReader` | 异步读写扩展方法（需 `use` 引入 Trait） | [tokio::io](https://docs.rs/tokio/latest/tokio/io/) |
| **定时与信号** | `time::sleep`、`time::timeout`、`time::interval`、`signal::ctrl_c` | 毫秒级时间轮定时、超时取消、OS 停机信号监听 | [tokio::time](https://docs.rs/tokio/latest/tokio/time/) · [signal](https://docs.rs/tokio/latest/tokio/signal/) |
| **本地文件** | `fs::read`、`fs::write`、`fs::File` | 内部通过 `spawn_blocking` 线程池包装（因 `epoll` 不支持磁盘文件） | [tokio::fs](https://docs.rs/tokio/latest/tokio/fs/) |
| **同步与通道** | `Mutex`、`RwLock`、`Semaphore`、`Notify`、`mpsc`/`oneshot`/`broadcast`/`watch` | 竞争时挂起 Future 而非阻塞 OS 线程 | [tokio::sync](https://docs.rs/tokio/latest/tokio/sync/) |

> **高频生产避坑要点**（全部在 `Lab 2` 中逐一代码复现）：① 绝不在异步工作线程调 `std::thread::sleep`/重计算，改用 `spawn_blocking` 或 `rayon`；② 95% 内存临界区仍用 `std::sync::Mutex` 并确保在 `.await` 前 `drop` 守卫，仅需跨 `.await` 持锁时才换 `tokio::sync::Mutex`；③ `loop { select! }` 中慎用非取消安全 API（如 `read_exact`），改用 `pin!` 复用或 `spawn` 隔离。

---

## 三、异步通道：为什么有了 `std::sync::mpsc` 还要它？

### 1. 存在的根本原因

`std::sync::mpsc::Receiver::recv()` 在队列空时会通过 `futex_wait` **直接把底层 OS 工作线程挂起睡死**。在 Tokio 工作线程里一旦调用同步 `recv()`，这个核上排队的另外几千个异步任务全部被活活饿死。

**异步通道（`tokio::sync`）的区别**：队列空或满时，`recv().await` / `send().await` 只是登记 `Waker` 并返回 `Poll::Pending`，**底层 OS 线程立刻去跑别的任务**。

### 2. 四大异步通道选型与用法（[docs.rs/tokio::sync](https://docs.rs/tokio/latest/tokio/sync/)）

| 通道 | 模式 | 核心特性 | 典型实战场景 |
|---|---|---|---|
| **`mpsc`** | 多发一收（有界/无界） | 支持有界背压（`send().await` 满时挂起） | 异步任务流水线、连接写队列、Actor 信箱 |
| **`oneshot`** | 一发一收、**仅发 1 次** | 极轻量，发送端不阻塞 | 给 Actor / `rayon` 派活后 `.await` 等单次结果 |
| **`broadcast`** | 多发多收（全量广播） | 每个订阅者收到后续全部消息（慢消费者报 `Lagged`） | 聊天室广播、多订阅者事件总线 |
| **`watch`** | 一发多收（**只留最新值**） | 覆盖旧值、不积压内存 | 全局配置热更新、全服务**优雅停机信号** |

```rust
use tokio::sync::{mpsc, oneshot, watch};

// 1. mpsc + oneshot：经典 Actor 请求-响应模式
let (tx, mut rx) = mpsc::channel::<(String, oneshot::Sender<usize>)>(32);
tokio::spawn(async move {
    while let Some((req, reply)) = rx.recv().await {
        let _ = reply.send(req.len());
    }
});
let (reply_tx, reply_rx) = oneshot::channel();
tx.send(("hello".into(), reply_tx)).await.unwrap();
assert_eq!(reply_rx.await.unwrap(), 5);

// 2. watch：广播优雅停机信号
let (stop_tx, mut stop_rx) = watch::channel(false);
let _ = stop_tx.send(true);
stop_rx.changed().await.unwrap();
```

---

## 四、流（`Stream`）：异步版的 `Iterator`

### 1. 基本原理

`Future` 随时间产出 **1 个值**；当需要随时间陆续产出**一连串值**（TCP 分帧消息、WebSocket 推送、数据库游标、定时心跳）时，使用 `Stream` Trait（目前位于生态库 [`futures-core`](https://docs.rs/futures-core) / [`tokio-stream`](https://docs.rs/tokio-stream)，尚未进入标准库）：

```rust
// 核心签名：Future::poll 与 Iterator::next 的结合体
pub trait Stream {
    type Item;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>>;
}
```

- 返回 `Poll::Pending` → 下一条数据还没到，挂起等 `Waker` 唤醒；
- 返回 `Poll::Ready(Some(item))` → 产出一个元素；
- 返回 `Poll::Ready(None)` → 流已彻底结束。

### 2. 基本用法（`StreamExt`）

类似 `Iterator`，实际开发只需引入扩展 Trait **`tokio_stream::StreamExt`**（或 `futures::StreamExt`），即可使用 `.next().await`、`.map()`、`.filter()`、`.timeout()`、`.merge()` 等全套组合子：

```rust
use tokio_stream::{self as stream, StreamExt};

let mut s = stream::iter(vec![1, 2, 3]).map(|x| x * 10);
while let Some(v) = s.next().await {
    println!("item = {v}");
}
```

---

## 五、常用异步生态速览与配套 Labs

### 1. 高频生产生态（附官方文档）

- **[`futures`](https://docs.rs/futures)**：官方实验田，提供 `FuturesUnordered`、`StreamExt` 与跨运行时组合子。
- **[`axum`](https://docs.rs/axum)**：Tokio 官方团队维护的现代化 Web 框架，零宏路由、与 `tower` 中间件深度集成。
- **[`reqwest`](https://docs.rs/reqwest)**：事实标准异步 HTTP 客户端。
- **[`sqlx`](https://docs.rs/sqlx)**：纯 Rust 异步数据库驱动（编译期 SQL 校验、RAII 自动回滚事务）。
- **[`embassy`](https://embassy.dev/)**：无堆无 OS 的嵌入式裸机异步运行时。

### 2. 配套实战与面试 Labs（`labs/async-rust/`）

```bash
cd labs/async-rust
cargo run --bin lab1_mini_future_executor    # 手写 TimerFuture + 40 行极简 Executor（打破黑盒）
cargo run --bin lab2_tokio_pitfalls          # 异步高危坑全家桶：阻塞饥饿 / 跨 await 持锁 / 取消安全 / 惰性
cargo run --bin lab3_fanout_limit_timeout    # 高并发聚合：JoinSet + Semaphore 限流 + timeout 降级
cargo run --bin lab4_channel_stream_shutdown # mpsc + oneshot Actor、StreamExt 流消费、watch 优雅停机
cargo run --bin lab5_mini_tcp_chat           # 迷你高并发 TCP 广播服务器（TcpListener + broadcast + 优雅停机）
```
