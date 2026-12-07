# 6.1 异步演进与无栈状态机

> **对应原书**：Ch 17.0–17.1（Parallelism vs Concurrency、Futures & Async Syntax）

**核心结论**：Rust 异步并不是凭空发明的语法糖，而是互联网并发撞穿 OS 线程墙（C10K）后的必然产物。为了在**无 GC、零运行时税、支持 C FFI 与裸机嵌入式**的前提下恢复线性代码写法，Rust 选择了**编译期无栈状态机**——将每个 `async fn` 静态翻译成一个匿名 `enum`。

---

## 一、历史演进：从“一连接一线程”到“栈丢失”痛点

### 1. 并发 vs 并行，以及 C10K 的逼宫

- **并发（Concurrency）**：单个执行单元在多个任务之间交替推进（单核也能并发）；
- **并行（Parallelism）**：多个 CPU 核心同一时刻物理同时执行多个任务。

在 5.1 中我们看到，标准库 `std::thread` 采用 1:1 OS 线程模型，非常适合 **CPU 密集型并行**（线程数 ≈ CPU 核数）。但面对高并发 **I/O 密集型服务**（万级以上长连接、网关、微服务），1:1 阻塞模型在 1999 年正式撞上 **C10K 问题**：1 万条连接若配 1 万个 OS 线程，仅线程栈就要吞掉数十 GB 内存，上下文切换耗干 CPU；而传统线程池只能做到连接关闭后的串行复用，无法在连接等待网络包的间隙去服务别的连接。

操作系统通过 **I/O 多路复用（`epoll` / `kqueue` / `io_uring`）** 解决了底层通知难题：1 个 OS 线程就能监听 10 万个非阻塞流式 `fd`，无事 0% CPU 休眠，有事 $O(K)$ 批量唤醒（完整内核原理见 [Linux 03：I/O 多路复用](/linux/03-io-multiplexing)）。

### 2. 真实业务场景下的“栈丢失”痛点

`epoll` 解决了 OS 层问题，却把一道棘手难题甩给了用户态代码。看一个最常见的后端业务：**从客户端读 `user_id` → 查网络数据库拿余额 → 写回客户端**。

> **先破除一个常见错觉**：在异步框架里，**查 MySQL / PostgreSQL / Redis 和收客户端 HTTP 请求本质完全一样**——连接网络数据库在 OS 眼里只是另一条 TCP 流式 `fd`（`db_fd`），同样注册进同一个 `epoll` 循环。（只有 SQLite 这类读写本地磁盘文件的嵌入式库走不了 `epoll`，才需扔进后台阻塞线程池。）

在**阻塞模式（一连接一线程）**下，代码极其自然：

```rust
fn handle(client_fd: Fd, db_fd: Fd) {
    let req = read_blocking(client_fd);          // 挂起时，client_fd/db_fd 留在线程栈上
    let uid = parse_uid(&req);                   // 局部变量 uid 留在线程栈上
    write_blocking(db_fd, build_sql(uid));
    let resp = read_blocking(db_fd);             // 再挂起 10ms，uid 与行号仍由 OS 栈保存
    write_blocking(client_fd, format!("{uid}: {resp}"));
}
```

但换到 **`epoll` 非阻塞模式**后，一旦 `read(client_fd)` 或 `read(db_fd)` 返回 `EAGAIN`（数据还在路上），**当前函数必须立刻 `return` 把 OS 线程让出去**——函数一 `return`，栈帧瞬间销毁，局部变量 `uid` 和“刚才跑到第几行”灰飞烟灭。

---

## 二、恢复线性代码的三条路线与业界现状

内核只管唤醒线程并带回就绪的 `fd` 与 `Token`，不管用户态如何恢复执行现场。历史上语言与框架围绕“挂起时如何保存现场”演化出了三条路径：

### 1. 早期无栈方案：手写状态机与回调地狱

- **手写状态机（C / Nginx）**：手动在堆上建 `ConnContext` 结构体保存 `uid` 和 `enum Step` 进度。性能登峰造极，但业务稍有分支循环就会状态爆炸。
- **嵌套回调（早期 Node.js / Netty）**：利用闭包把**捕获的局部变量环境**（注：机器码仍在 `.text` 段，放堆上的是环境数据与函数指针）存进堆里。虽免于手写 `Step`，却陷入回调地狱、每步堆分配且极难做错误处理与取消。

### 2. 有栈协程（Stackful Coroutine）：自己造小栈、运行时切栈

代表是 **Go `goroutine`**（初始 2 KB 可扩容连续栈 + GMP 调度器 + `netpoll`）与 **Java 21 虚拟线程**（2023 年 Project Loom 正式发布，挂起时将 JVM 栈帧拷到堆上；JDK 24 已彻底修复早期 `synchronized` Pinning 痛点，使存量同步代码零改造即可扛高并发，大幅加速了传统反应式 WebFlux 的退潮）。

- **优点**：没有 `async`/`await` 函数染色，同步写法直接享受高并发。
- **代价**：栈扩容与指针修正强依赖 **GC 与重型运行时**，无法 `no_std`，且 C FFI 必须切回 OS 大栈（CGo 开销高）。

### 3. 无栈状态机（Stackless Coroutine）：编译器代写状态机

代表是 **C# 5.0**（2012 年首创 `async/await`）、**JS/TS**、**Python `asyncio`**、**C++20** 与 **Rust**。所有任务共用底层 OS 线程原生栈，编译器在编译期将 `async fn` 翻译成状态机。

- **Node.js 的“单线程事件循环”**：本质是一层永不退出的 `while (true)` 循环（`libuv`），不断执行“到期定时器 → I/O 回调 → `epoll_wait` 休眠等待 → 唤醒继续循环”。执行 JS 业务的线程仅 1 个（无多线程锁，但同步重计算会卡死全服；后台另养 4 线程默认池处理磁盘与 DNS）。
- **Python 的历史双轨**：早期 Python 2 靠第三方有栈协程 `gevent`/`greenlet` + Monkey Patch 扛并发；Python 3.5+ 官方确立无栈 `asyncio`（从生成器 `yield` 演进而来）为主力。
- **为什么 Rust 只能选无栈路线？** Rust 在 1.0 前（2014 年）果断移除了内置有栈绿线程 `libgreen`——无 GC、零运行时税、C FFI 零切栈与裸机嵌入式（如 `embassy`）决定了**编译期无栈状态机**是唯一正解。

---

## 三、双 `fd` 业务代码脱糖：编译器到底生成了什么？

分清三个层次，就绝不会再把业务代码和底层机制搅混：**真实业务代码（只写 `async`/`.await`）** → **编译器展开层（生成 `enum` 状态机与 `poll`）** → **运行时层（Tokio 驱动与调 `epoll`）**。

### 1. 真实业务代码（2 个 `fd`）

```rust
async fn handle(client_fd: Fd, db_fd: Fd) -> i64 {
    let req = async_read(client_fd).await; // 挂起点 1：等客户端发包
    let uid = parse_uid(&req);
    let resp = async_read(db_fd).await;    // 挂起点 2：等数据库回包
    parse_balance(&resp) + uid
}
```

### 2. 编译器生成的等价状态机（概念伪代码）

编译器把每个 `.await` 点切成枚举变体，**只把跨 `.await` 之后还要用的局部变量塞进字段**（不跨 `.await` 的临时变量留在 OS 栈上）：

```rust
enum HandleFuture {
    Start { client_fd: Fd, db_fd: Fd },
    WaitClient { read_fut: ReadFuture, db_fd: Fd }, // 等 client，保留后续要用的 db_fd
    WaitDb { db_fut: ReadFuture, uid: i64 },        // client 已用完丢弃，保留 uid
    Done,
}
```

### 3. `let a = handle2(); a.await` 的嵌套同构

调用 `async fn`（如 `let a = handle2(client_fd);`）**一行网络代码都不会执行**，只是构造出一个停在 `Start` 状态的普通结构体/枚举值。而 `.await` 并不是独立运行的阻塞语句，它是写给编译器的指令——**把子状态机嵌进外层状态机字段，在运行时 `poll` 外层时顺手把 `cx` 透传下去 `poll` 子状态机**：

```rust
// 概念展开：外层 handle 里写 `let uid = handle2(client_fd).await;`
match self {
    HandleFuture::WaitHandle2 { sub_fut, db_fd } => {
        // 同构透传：原样把运行时传来的 cx 往下传给子状态机
        match Pin::new(sub_fut).poll(cx) {
            Poll::Pending => return Poll::Pending, // 子状态机遇 EAGAIN，外层立刻冒泡让出线程
            Poll::Ready(uid) => {
                *self = HandleFuture::WaitDb { db_fut: async_read(*db_fd), uid };
            }
        }
    }
    // ...
}
```

整个异步世界因此彻底同构：只有最底层的**叶子 Future**（如 `TcpStream::read`、`sleep`）真正碰 `epoll` 登记事件，所有上层业务 `async fn` 只是把子 Future 平铺嵌进自己的 `enum` 并透传 `poll(cx)`——**整条调用链合并为单块紧凑内存，零中间堆分配**。

> 状态机造好了，但三个核心问题随之浮出水面：① 谁来推状态机、怎么取消？② `epoll` 醒来后怎么精准找回对应状态机？③ 状态机跨 `.await` 借用局部变量时会发生什么？这正是下一篇 [6.2 `Future`、`Waker` 与 `Pin` 机制](/rust/06-async/02-future-pin) 要拆解的三大齿轮。
