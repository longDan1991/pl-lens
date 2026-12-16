# 6.3 Tokio 基础用法、异步通道与流

> **对应原书**：Ch 17.2–17.4、Ch 17.6 + 生产级 [Tokio](https://tokio.rs/) 实战全貌  
> **官方文档总入口**：[docs.rs/tokio](https://docs.rs/tokio) · [Tokio Official Tutorial](https://tokio.rs/tokio/tutorial) · [GitHub](https://github.com/tokio-rs/tokio)

**核心结论**：[6.1](/rust/06-async/01-async-model) 与 [6.2](/rust/06-async/02-future-pin) 讲透了无栈状态机、运行时发动机与 `Pin` 的底层机理。本篇全部转向生产工具箱：按**启动与定时 → 并发编排与任务派发 → 异步网络/HTTP/文件与阻塞隔离 → 异步通道与同步原语 → 异步流 `Stream` → 取消安全与优雅停机**六步建立 Tokio 实战全貌。

---

## 一、启动入口与定时三件套

### 1. 运行时启动：`#[tokio::main]`

Rust 二进制的入口永远是同步的 `fn main()`，通过过程宏 `#[tokio::main]` 展开为构建 `Runtime` 并调用 `block_on(...)` 点火（详见 [tokio::runtime](https://docs.rs/tokio/latest/tokio/runtime/)）：

- **默认多线程模式（`multi_thread`）**：`#[tokio::main]` 默认启动 **= CPU 核数**条核心异步工作线程，通过 Work-Stealing 在多核上真正并行 `poll()`。
- **单线程模式（`current_thread`）**：`#[tokio::main(flavor = "current_thread")]`，适合 CLI、单元测试或需要运行 `!Send` 任务的场景。

### 2. 定时三件套（[tokio::time](https://docs.rs/tokio/latest/tokio/time/)）

- **`sleep(dur).await`**：异步延时，只挂起当前 Future，**绝不阻塞 OS 工作线程**（严禁误用 `std::thread::sleep`）。
- **`interval(dur)`**：周期定时器，调用 `ticker.tick().await` 等待下一次触发。**关键细节：第 1 次 `tick().await` 在 `0ms` 立刻返回**，之后才每隔 `dur` 触发一次。
- **`timeout(dur, fut).await`**：给任意 Future 套超时限制，返回 `Result<T, Elapsed>`；超时瞬间直接 **`Drop` 取消**原 Future。

```rust
use std::time::Duration;
use tokio::time::{interval, sleep, timeout};

async fn slow_query() -> &'static str {
    sleep(Duration::from_millis(300)).await;
    "db ok"
}

#[tokio::main]
async fn main() {
    sleep(Duration::from_millis(50)).await;

    let mut ticker = interval(Duration::from_millis(100));
    for i in 0..3 {
        ticker.tick().await; // 第 0 次在 0ms 立刻就绪
        println!("tick #{i}");
    }

    match timeout(Duration::from_millis(150), slow_query()).await {
        Ok(res) => println!("成功: {res}"),
        Err(_) => println!("150ms 超时，slow_query 已被 Drop 取消"),
    }
}
```

---

## 二、并发编排与任务派发

在同一个 `async fn` 内连续写两个 `.await` 是**串行执行**。要并发推进多个异步操作，Tokio 提供了四类核心工具（详见 [tokio::task](https://docs.rs/tokio/latest/tokio/task/) 与 [tokio macros](https://docs.rs/tokio/latest/tokio/#macros)）。

### 1. 同任务内并发：`tokio::join!` 与 `tokio::try_join!`

两者把固定数量的 Future 合并为当前任务内的一个组合状态机，在同一工作线程上交替 `poll`——**零堆分配、不要求 `Send + 'static`**，可以直接借用当前函数的局部栈变量：

- **`tokio::join!(a, b)`**：等所有分支全部完成，返回元组 `(A, B)`。
- **`tokio::try_join!(a, b)`**：要求各分支返回 `Result`；任一分支返回 `Err` 时立刻短路，并 **`Drop` 取消**其余未完成分支。

```rust
let uid = String::from("u_42");
// 两个分支安全借用 &uid，并发执行
let (user, orders) = tokio::join!(fetch_user(&uid), fetch_orders(&uid));
let res = tokio::try_join!(fetch_user(&uid), fetch_orders(&uid));
```

### 2. 多路竞速与事件路由：`tokio::select!`

`select!` 同时轮询多个分支，**只要任意一个分支返回 `Poll::Ready`，就执行对应分支的处理块，并把其余未完成分支当场 `Drop` 取消**。

其语法刻意模仿 `match`（等号右侧写不带 `.await` 的 Future，等号左侧接结果，`=>` 右侧就地消化），原因是各分支的返回类型与后续动作通常完全不同，强类型系统无法像 `join!` 那样简单返回统一元组：

```rust
use std::time::Duration;
use tokio::time::sleep;

tokio::select! {
    val = slow_query() => {
        println!("拿到结果: {val}");
    }
    _ = sleep(Duration::from_millis(50)) => {
        // 50ms 先到：slow_query() 在此处立刻 Drop，不会继续消耗资源
        println!("50ms 超时");
    }
}
```

### 3. 后台独立任务：`tokio::spawn` 与 `JoinHandle`

Rust 的 Pull 模型下，直接调用 `let f = work();` 不会执行任何代码；**`tokio::spawn(fut)` 正是“主动点火”的入口**——调用瞬间就把 `fut` 打包成独立 `Task` 塞进 Tokio 就绪队列，**即使不 `.await` 返回值也会立刻开跑**。

- **`JoinHandle<T>` 是“取件单”而非 `fut` 本体**：对它 `.await` 是为了等待后台任务结束并取回 `Result<T, JoinError>`（`JoinError` 区分任务中途 `panic!` 或被 `abort()` 取消）。
- **为何强制 `Send + 'static`？** 后台任务可能比当前栈帧活得更久（必须 `'static`，不能借局部栈变量），且多线程 Work-Stealing 调度器可能在 `.await` 后把任务偷到另一条 OS 线程继续 `poll`（必须 `Send`）。

### 4. 动态数量并发：`tokio::task::JoinSet`

处理动态长度的批量任务时，首选 `JoinSet`（离开作用域 `Drop` 时会自动 `abort` 全部未完成任务）：

- `set.spawn(fut)` / `set.spawn_blocking(f)`：派发新任务（立刻开跑）。
- `set.join_next().await`：按完成顺序逐个收割（`Option<Result<T, JoinError>>`），适合“谁先返回先处理”或“凑齐前 N 个成功即 `break`”。
- `set.join_all().await`（Tokio 1.40+）：等待全部完成并返回 `Vec<T>`。
- `set.try_join_next()`：非阻塞试收割。
- `set.abort_all()` / `set.shutdown().await` / `set.detach_all()`：中止、等待清理退出或解除托管。

```rust
use tokio::task::JoinSet;

let mut set = JoinSet::new();
for id in 1..=5 {
    set.spawn(async move { id * 100 });
}
while let Some(res) = set.join_next().await {
    println!("收到结果: {}", res.unwrap());
}
```

---

## 三、异步网络、HTTP 客户端、文件与阻塞隔离

### 1. 传输层网络 I/O（[tokio::net](https://docs.rs/tokio/latest/tokio/net/) · [tokio::io](https://docs.rs/tokio/latest/tokio/io/)）

`TcpListener` / `TcpStream` / `UdpSocket` 底层由 `mio` 驱动。使用时注意两个 Rust 特有细节：

1. **读写方法位于扩展 Trait**：必须显式 `use tokio::io::{AsyncReadExt, AsyncWriteExt}`（按行读写套 `BufReader::new(socket).lines()` 并引入 `AsyncBufReadExt`）。
2. **全双工并发读写需拆分句柄**：受借用规则约束，不能同时持有两个 `&mut socket`；若要在同一连接上边读边写，调 **`let (reader, writer) = socket.into_split();`** 拆为独立读写半部。

```rust
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

let listener = TcpListener::bind("127.0.0.1:8080").await?;
loop {
    let (mut socket, _peer) = listener.accept().await?;
    tokio::spawn(async move {
        let mut buf = [0u8; 1024];
        loop {
            match socket.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if socket.write_all(&buf[..n]).await.is_err() { break; }
                }
            }
        }
    });
}
```

### 2. HTTP 客户端：`reqwest`（[docs.rs/reqwest](https://docs.rs/reqwest)）

Tokio 只封装到传输层，异步 HTTP 客户端事实标准是 **`reqwest`**（底层 `hyper` + `tokio`）。**生产铁律：全局复用同一个 `Client`**（内部自带连接池与 TLS 缓存，`clone` 仅 `Arc` 计数 `+1`），切忌在循环里反复调 `reqwest::get()` 重建连接池。

```rust
use reqwest::Client;
use std::time::Duration;

let client = Client::builder().timeout(Duration::from_secs(5)).build()?;
let body = client
    .get("https://api.example.com/users/1")
    .send().await?
    .error_for_status()? // 非 2xx 转为 Err（默认 404/500 仍返回 Ok(Response)）
    .text().await?;      // 反序列化 JSON 可直接调 .json::<User>().await?
```

### 3. 本地文件与阻塞隔离（[tokio::fs](https://docs.rs/tokio/latest/tokio/fs/)）

因 Linux `epoll` 不支持普通本地磁盘文件，`tokio::fs` 底层把每次文件操作包装进 **`spawn_blocking` 后台线程池**执行。注意：**在循环里高频小块调用 `file.write_all(...).await` 不会创建海量线程，但每次 `.await` 都要经历“堆拷贝切片 → 跨线程派单 → 系统调用 → `Waker` 唤醒回传”的调度损耗**；高频小块读写务必套 **`tokio::io::BufWriter`** 攒批，或整段打包进单次 `spawn_blocking`。

Tokio 内部维护**两套完全独立的线程池**——核心异步工作池（= CPU 核数，专跑非阻塞 Future）与弹性阻塞池（`spawn_blocking`，上限 512 线程，空闲自动回收）。遇到阻塞活必须按性质分流：

- **同步阻塞 I/O / 同步库**（`std::fs`、SQLite、同步 C SDK）→ **`tokio::task::spawn_blocking(move || ...).await`**。
- **重度 CPU 密集计算**（密码哈希、编解码、大聚合）→ 交给 **`rayon`**（线程数 = CPU 核数），用 `tokio::sync::oneshot` 把结果接回异步世界，避免数百个阻塞线程同时抢 CPU 核打爆上下文切换。

---

## 四、异步通道与同步原语（[tokio::sync](https://docs.rs/tokio/latest/tokio/sync/)）

### 1. 为什么异步代码还需要通道？

- **短命“请求 → 响应”确实不需要通道**：直接 `foo().await` 拿返回值即可。
- **常驻任务协作必须靠通道或共享同步**：如聊天室连接 A 给连接 B 推消息、主任务广播优雅停机、多写一的 Actor 独占状态。在多线程 + 严格所有权的 Rust 里，独立的 `tokio::spawn` 任务不能共享裸 `&mut` 变量，异步通道是最自然的跨任务所有权传递方式。
- **为何不能用 `std::sync::mpsc`？** 同步 `recv()` 在队列空时会通过 `futex_wait` **睡死底层 OS 工作线程**，连累同线程上排队的几千个异步任务全部饿死；`tokio::sync` 通道空/满时只登记 `Waker` 返回 `Pending`，立刻释放工作线程。

### 2. 四大异步通道选型

“几发几收”由**句柄能否复制（`tx`/`rx` 是否可 `Clone` 或 `subscribe`）**与**消费语义**共同决定：

- **`mpsc`**（多发一收，`tx` 可 `Clone`、`rx` 唯一）：有界队列消费（`mpsc::channel(N)` 满时 `send().await` 异步背压；所有 `tx` 均 `Drop` 后 `rx.recv().await` 返回 `None`）。适用：流水线、写队列、Actor 信箱。
- **`oneshot`**（一发一收，均不可 `Clone`）：`tx.send(v)` 消耗自身所有权，一生只发一次。适用：配 `mpsc` 实现 **Actor 请求-响应**（发命令时附带 `oneshot::Sender` 当回信信封），或接收 `rayon` 计算结果。
- **`broadcast`**（多发多收，`tx` 可 `Clone`、`tx.subscribe()` 派生多个 `rx`）：广播扇出，每个订阅者各自拿一份拷贝（要求 `T: Clone`）；慢消费者被覆盖时收到 `RecvError::Lagged(n)`，不拖死发送端。适用：聊天室广播、事件扇出。
- **`watch`**（一发多收，`tx` 唯一、`rx` 可 `Clone`）：最新状态板，不积压历史队列，只保留最新值。适用：配置热更新、全服务**优雅停机信号**。

> 若需要“多发多收，且每条消息只被某一个消费者抢走”的 MPMC 工作池，生态常用 [`async-channel`](https://docs.rs/async-channel) 或 [`flume`](https://docs.rs/flume)。

```rust
use tokio::sync::{mpsc, oneshot};

enum Cmd {
    GetBalance { uid: u64, reply: oneshot::Sender<i64> },
}

let (tx, mut rx) = mpsc::channel::<Cmd>(32);
tokio::spawn(async move {
    while let Some(Cmd::GetBalance { uid, reply }) = rx.recv().await {
        let _ = reply.send((uid * 10) as i64);
    }
});

let (reply_tx, reply_rx) = oneshot::channel();
tx.send(Cmd::GetBalance { uid: 42, reply: reply_tx }).await.unwrap();
let balance = reply_rx.await.unwrap();
```

### 3. 异步限流 `Semaphore` 与两把 `Mutex`

**`Semaphore`（信号量）**：控制最大并发度（挂 `N` 把钥匙），靠 RAII 许可守卫在 `Drop` 时自动归还，无需手动释放：

- `sem.acquire().await`（借用版）、`sem.try_acquire()`（非阻塞拒单）、`sem.acquire_many(k).await`（加权限流）。
- **跨 `tokio::spawn` 标准写法**：必须用 **`Arc<Semaphore>` + `acquire_owned().await`**；在 `spawn` **之前**领钥匙形成天然背压（防止瞬间创建海量空等任务）；且任务内必须绑定具名变量 `let _permit = permit;`。

```rust
use std::sync::Arc;
use tokio::sync::Semaphore;

let sem = Arc::new(Semaphore::new(5)); // 最多 5 并发
for url in urls {
    // 在 spawn 之前领钥匙，控制内存中活跃任务数
    let permit = Arc::clone(&sem).acquire_owned().await.unwrap();
    tokio::spawn(async move {
        let _permit = permit; // 严禁写成 `let _ = permit;`（会立刻 Drop 导致限流失效）
        do_http_get(&url).await;
    });
}
```

**`std::sync::Mutex` vs `tokio::sync::Mutex`**：
- **95% 场景继续用 `std::sync::Mutex`**（临界区仅内存读写）：用 `{ ... }` 缩紧作用域确保守卫在 `.await` 前 `drop`，零异步调度开销且编译器会靠 `!Send` 帮你拦截误跨 `.await`。
- **5% 场景才换 `tokio::sync::Mutex`**：确实必须**跨 `.await` 持锁**（如串行复用同一个异步连接对象），竞争时挂起 Future 而非 OS 线程。

---

## 五、异步流（`Stream`）

`Future` 随时间产出 1 个值；当需要持续产出一连串值（SSE/LLM 分块响应、WebSocket 消息、TCP 新连接、定时心跳、数据库游标）时，使用 **`Stream`**——四象限里与 `Iterator` 对应的异步多值抽象：

- 同步单值 `T` / 同步多值 `Iterator<Item = T>`
- 异步单值 `Future<Output = T>` / 异步多值 `Stream<Item = T>`

```rust
// 位于 futures-core / tokio-stream（尚未进入标准库稳定版）
pub trait Stream {
    type Item;
    fn poll_next(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>>;
}
```

- `Poll::Pending`（下一条未到，挂起等唤醒）、`Poll::Ready(Some(item))`（产出一项）、`Poll::Ready(None)`（流结束）。
- **消费与组合子**（[docs.rs/tokio-stream](https://docs.rs/tokio-stream) · [docs.rs/futures-core](https://docs.rs/futures-core)）：引入 `tokio_stream::StreamExt`，用 `while let Some(v) = s.next().await` 消费，支持 `.filter()` / `.map()` / `.throttle()` / `.take()` / `.merge()` 等算子。得益于 **Pull 模型**，下游消费慢就晚点调 `.next().await`，上游自然不被 `poll_next`，**背压零成本天然成立**。
- **动态多路合并与构造**：动态增删的多条流（如在线连接）可统一丢进 **`tokio_stream::StreamMap`**；构造自定义流最推荐用 `mpsc` + `ReceiverStream::new(rx)`（免碰 `Pin`），或使用 `async-stream` crate 的 `stream! { yield x; }`。
- **为何很多 Tokio / `reqwest` API 没直接实现 `Stream`？** 因 `Stream` 尚未稳定进 `std`，为避免锁死生态版本，常见对象直接提供原生异步循环方法（`rx.recv().await`、`listener.accept().await`、`resp.chunk().await`），需要组合算子或泛型抽象时再用 `tokio_stream::wrappers::*` 套壳即可。

```rust
use std::time::Duration;
use tokio_stream::StreamExt;

let mut s = tokio_stream::iter(1..=100)
    .filter(|x| x % 2 == 0)
    .map(|x| x * 10)
    .throttle(Duration::from_millis(100))
    .take(5);

while let Some(v) = s.next().await {
    println!("item = {v}");
}
```

---

## 六、取消安全、优雅停机与高频实战踩坑

### 1. Drop 即取消与取消安全（Cancellation Safety）

Pull 模型下，取消任务无需全链路透传取消令牌——`timeout` 超时、`select!` 落败或 `handle.abort()`（在下一次 `.await` 点生效）都会直接 **`Drop` 状态机**，按 RAII 清理资源。

但在 **`loop { select! { ... } }`** 中，粗暴 `Drop` 会引出**取消安全**问题：一个 Future 跑到一半被 `Drop`，会不会把已读出的半截数据吞掉？

- **取消安全（可放心放进 `loop { select! }`）**：`mpsc::Receiver::recv()`、`broadcast::Receiver::recv()`、`watch::Receiver::changed()`、`TcpListener::accept()`、`AsyncReadExt::read()`、`Lines::next_line()`。
- **非取消安全（被打断会丢半截进度）**：`AsyncReadExt::read_exact()`、`AsyncWriteExt::write_all()`、`tokio::io::copy()` 及含多个 `.await` 的复合 `async fn`（每个 Tokio 方法的 docs.rs 页面均有 **`Cancel safety`** 专节说明）。
- **两种解法**：① 将非取消安全 Future 挪到 `loop` 外并用 **`tokio::pin!(fut)`** 固定，在 `select!` 里借用 `&mut fut` 复用（暂停而非 `Drop`）；② `tokio::spawn` 出去独立跑完，通过 `mpsc` 传回完整结果。

### 2. 生产级优雅停机（Graceful Shutdown）三部曲

`main()` 直接 `return` 会强杀仍在途的 `spawn` 任务。标准三步骨架：

1. **监听系统信号**：`tokio::signal::ctrl_c()`（Linux/K8s 容器同时监听 `SIGTERM`，见 [tokio::signal](https://docs.rs/tokio/latest/tokio/signal/)）；
2. **广播停机通知**：用 `watch::channel(false)`（或支持级联取消的 [`tokio_util::sync::CancellationToken`](https://docs.rs/tokio-util)）通知所有常驻任务停止接新活；
3. **等待在途任务收尾**：每个子任务持有一份永不发消息的 `mpsc::Sender<()>`，主任务先 `drop` 自己那份，再配合兜底 `timeout` 等待 `done_rx.recv().await` 返回 `None`。

```rust
use std::time::Duration;
use tokio::sync::{mpsc, watch};

let (stop_tx, stop_rx) = watch::channel(false);
let (done_tx, mut done_rx) = mpsc::channel::<()>(1);

for id in 0..3 {
    let mut my_stop = stop_rx.clone();
    let _my_done = done_tx.clone();
    tokio::spawn(async move {
        tokio::select! {
            _ = do_long_work(id) => {}
            _ = my_stop.changed() => { /* 刷新缓冲后退出 */ }
        }
    });
}
drop(done_tx); // 必须释放主任务持有的最后一份发送端

tokio::signal::ctrl_c().await.unwrap();
let _ = stop_tx.send(true);
let _ = tokio::time::timeout(Duration::from_secs(5), done_rx.recv()).await;
```

### 3. 四大高频实战踩坑收口

1. **跨 `.await` 持有 `std::sync::MutexGuard` / `RefMut`**：守卫为 `!Send`，在 `tokio::spawn` 下直接触发 `E0277`；单线程下则会持同步锁挂起导致死锁。用 `{ ... }` 在 `.await` 前释放。
2. **在异步任务中跑同步阻塞或重度 CPU 循环**：霸占 Tokio 核心工作线程导致同线程海量任务饿死。按性质分别扔给 `spawn_blocking` 或 `rayon`。
3. **把 RAII 守卫写成 `let _ = ...;`**：`let _` 不绑定变量，守卫当场立即 `Drop`，锁或信号量限流瞬间静默失效；必须写成 `let _permit = ...;`。
4. **丢弃 `JoinHandle` 静默吞掉后台 `panic!`**：未 `.await` 的后台任务发生 `panic!` 不会让进程崩溃，错误随被丢弃的 `JoinHandle` 消失；长期任务应交给 `JoinSet` 托管或在内部统一捕获日志。

---

## 七、常用异步生态与配套 Labs

### 1. 高频生产生态

- **[`futures`](https://docs.rs/futures)**：跨运行时通用抽象与组合子（`FuturesUnordered`、`StreamExt`）。
- **[`axum`](https://docs.rs/axum)**：Tokio 官方团队维护的 Web 框架，与 `tower` 中间件深度集成。
- **[`reqwest`](https://docs.rs/reqwest)**：事实标准异步 HTTP 客户端。
- **[`sqlx`](https://docs.rs/sqlx)**：纯 Rust 异步数据库驱动（编译期 SQL 校验、RAII 自动回滚事务）。
- **[`tokio-util`](https://docs.rs/tokio-util)**：官方工具扩展（`CancellationToken`、`TaskTracker`、编解码帧 `Framed`）。
- **[`embassy`](https://embassy.dev/)**：无堆无 OS 的嵌入式裸机异步运行时。

### 2. 配套实战与排雷 Labs（`labs/async-rust/`）

```bash
cd labs/async-rust
cargo run --bin lab1_tokio_pitfalls          # 异步高危坑 4 合 1：阻塞饥饿 / 跨 await 持锁 / 取消安全 / 惰性
cargo run --bin lab2_fanout_limit_timeout    # 高并发聚合模板：JoinSet + Semaphore(4) 限流 + timeout 降级
cargo run --bin lab3_mini_tcp_chat           # 端到端高并发 TCP 广播服务器：into_split + broadcast + watch 优雅停机
```
