# 5.3 并发常用第三方库

> **定位**：Rust 标准库 `std::sync` 刻意只提供最小可用原语；本篇梳理真实生产环境中补齐标准库短板的 **5+1 个工业级并发 Crate**，附官方文档、实战代码与高危避坑。

---

## 一、标准库已经有了线程、锁和通道，为什么还要引第三方库？

标准库追求稳定性与零额外假设，但在高并发工程现场，很快会撞上五类典型瓶颈：

| 第三方库 | 替代 / 增强的标准库 | 解决的核心痛点 | 官方文档 |
|---|---|---|---|
| **`rayon`** | `thread::scope` + 手动 `chunks` | 手写分片、建线程与负载均衡繁琐 | [docs.rs/rayon](https://docs.rs/rayon) · [GitHub](https://github.com/rayon-rs/rayon) |
| **`parking_lot`** | `std::sync::{Mutex, RwLock}` | 去掉锁中毒 `.unwrap()`、1B 轻量锁、支持超时锁与写锁降级 | [docs.rs/parking_lot](https://docs.rs/parking_lot) · [GitHub](https://github.com/Amanieu/parking_lot) |
| **`crossbeam-channel`** | `std::sync::mpsc` | 补齐 MPMC（多消费者抢任务）与 `select!` 多路复用 | [docs.rs/crossbeam-channel](https://docs.rs/crossbeam-channel) · [GitHub](https://github.com/crossbeam-rs/crossbeam) |
| **`flume`** | `mpsc` + 异步通道桥接 | 同一条 MPMC 通道同时支持同步 `.send()` 与异步 `.send_async().await` | [docs.rs/flume](https://docs.rs/flume) · [GitHub](https://github.com/zesterer/flume) |
| **`dashmap`** | `Arc<Mutex<HashMap>>` | 分片锁拆散全局大锁竞争，提升高并发读写吞吐 | [docs.rs/dashmap](https://docs.rs/dashmap) · [GitHub](https://github.com/xacrimon/dashmap) |
| **`arc-swap`** | `Arc<RwLock<Config>>` | 读极多写极少场景下消除 `RwLock` 读锁缓存行乒乓 | [docs.rs/arc-swap](https://docs.rs/arc-swap) · [GitHub](https://github.com/vorner/arc-swap) |

---

## 二、`rayon`：一行代码吃满多核（数据并行）

在 [5.1](/rust/05-concurrency/01-threads) 中，用 `thread::scope` 手写分片求和需要自己算 `chunk_size`、管理句柄；若各分片计算量不均，还容易出现“一核忙死、七核干等”。

`rayon` 内置全局 **Work-Stealing（工作窃取）线程池**（默认线程数 = CPU 核数），空闲线程会自动从繁忙线程窃取任务，并把并行计算无缝接入迭代器生态：

```rust
use rayon::prelude::*;

let data: Vec<u64> = (1..=1_000_000).collect();

// 将 .iter() 改为 .par_iter()，自动切分、并行计算并归约汇总
let even_sum: u64 = data.par_iter().filter(|&&x| x % 2 == 0).sum();

// 大数组并行排序（通常比标准库 sort_unstable 快数倍）
let mut nums = vec![5, 1, 9, 3, 7];
nums.par_sort_unstable();
```

- **高危避坑**：**严禁在 `rayon` 线程池中执行阻塞 I/O（网络请求、慢磁盘读写）**。它的线程数固定等于 CPU 核数，I/O 阻塞会把整个计算池卡死；I/O 密集型并发应交给第 6 章的 `tokio`。

---

## 三、`parking_lot`：更轻、更快的 `Mutex` / `RwLock` 平替

标准库 `std::sync::Mutex` 每次加锁都要写 `.lock().unwrap()` 处理锁中毒（Poisoning），且不支持带超时的抢锁。`parking_lot` 提供了几乎一致的 API，直接去掉锁中毒包装，锁本体仅占 **1 字节**，且在多数竞争场景下性能优于标准库：

```rust
use parking_lot::{Mutex, RwLock};
use std::time::Duration;

let mu = Mutex::new(vec![1, 2]);
mu.lock().push(3); // 直接返回守卫，无需 .unwrap()

// 支持超时抢锁，避免异常情况下无限挂起
if let Some(mut guard) = mu.try_lock_for(Duration::from_millis(10)) {
    guard.push(4);
}

// RwLock 支持原子降级：写完后无缝降为读锁，期间不给其他写者插队机会
let rw = RwLock::new(10);
let mut w = rw.write();
*w += 1;
let r = parking_lot::RwLockWriteGuard::downgrade(w);
assert_eq!(*r, 11);
```

- **公平性优势**：`parking_lot::RwLock` 默认采用写优先/防饿死策略，比部分平台上的标准库 `RwLock` 更不易出现写线程长期饥饿。

---

## 四、`crossbeam-channel` 与 `flume`：工业级 MPMC 通道

### 1. `crossbeam-channel`：MPMC + `select!` 多路复用

标准库 `std::sync::mpsc` 底层引擎虽已吸收自 `crossbeam-channel`，但刻意隐藏了两项高频工程能力：**多消费者（`rx.clone()`）**与 **多通道 `select!`**。

```rust
use crossbeam_channel::{bounded, select, tick};
use std::time::Duration;

// 1. MPMC：tx 和 rx 均可 clone，多个 worker 线程并发从同一队列抢任务
let (tx, rx) = bounded::<String>(16);
let _rx_worker2 = rx.clone();
let _ = tx.send("task-1".into());

// 2. select!：同时监听业务通道与定时心跳，谁先就绪先处理谁
let ticker = tick(Duration::from_secs(1));
select! {
    recv(rx) -> msg => println!("收到任务: {msg:?}"),
    recv(ticker) -> _ => println!("心跳触发"),
}
```

### 2. `flume`：同步线程与异步任务的桥梁

当系统同时存在 **同步 CPU 线程** 与 **异步 `tokio` 任务** 时，`flume` 允许同一条 MPMC 通道两端自由混用 `.send()`/`.recv()` 与 `.send_async().await`/`.recv_async().await`，省去手写桥接层。

---

## 五、`dashmap`：分片锁并发哈希表

在多线程服务里，直接用 `Arc<Mutex<HashMap<K, V>>>` 会让所有并发请求撞在同一把全局大锁上。`dashmap` 将底层表按 Key 哈希拆分为多个独立分片（默认约为 CPU 核数 × 4），每个分片自带一把 `RwLock`——请求落到不同分片时完全并行：

```rust
use dashmap::DashMap;

let sessions: DashMap<String, u64> = DashMap::new();
sessions.insert("u_1".into(), 100);

if let Some(v) = sessions.get("u_1") {
    println!("uid = {}", *v);
}
```

- **头号高危避坑（同线程分片自死锁）**：`sessions.get("a")` 返回的 `Ref` 守卫**锁住了 `"a"` 所在的整个分片**。若在持有该守卫期间又调用 `sessions.insert("b", ...)` 或 `sessions.get_mut("b")`，一旦 `"a"` 与 `"b"` 恰好哈希到**同一个分片**，就会立刻触发同线程读升写**自死锁**！
- **铁律**：拿到值后立刻拷贝/克隆并让守卫 `Drop`，**绝不嵌套持有同一个 `DashMap` 的多个守卫**。

---

## 六、`arc-swap`：读极多、写极少的无锁快照热更新

在 [5.2](/rust/05-concurrency/02-sync-primitives) 中我们看到，`RwLock::read()` 每次都要原子修改内部读者计数，多核高频并发读时会触发严重的缓存行乒乓（Cache Line Bouncing）。

对于**每秒读百万次、几分钟才热更新一次**的全局配置、路由表或黑名单，`arc-swap` 通过**写时整份构造新 `Arc<T>` 并原子切换指针**，让读路径彻底无锁、零共享计数写竞争：

```rust
use arc_swap::ArcSwap;
use std::sync::Arc;

let cfg = ArcSwap::from_pointee(vec!["node-1", "node-2"]);

// 读路径：拿到当前版本快照，几乎零同步开销
let snapshot = cfg.load();
println!("nodes = {:?}", **snapshot);

// 写路径（后台热更新）：构造全新版本，原子替换指针；旧版本由正在读它的线程用完后自动 Drop
cfg.store(Arc::new(vec!["node-1", "node-2", "node-3"]));
```

- **适用边界**：若写操作频繁或对象体积巨大，每次整份克隆重建成本过高，应退回 `Mutex` 或 `DashMap`。

---

## 七、一页选型决策树

平时写小工具或低竞争代码，**先坚守 `std::sync` + `thread::scope`**，不要过早引入依赖；当压测或需求出现下面明确信号时再精准引入：

- CPU 密集批量计算/排序想一行吃满多核 → **`rayon`**
- 厌倦 `.lock().unwrap()`，或需要超时抢锁 / 写锁降级 → **`parking_lot`**
- 需要多消费者并发抢同一队列，或 `select!` 多路复用 → **`crossbeam-channel`**（需桥接同步与异步换 **`flume`**）
- `Arc<Mutex<HashMap>>` 成为并发热点瓶颈 → **`dashmap`**（严守不嵌套持守卫铁律）
- 全局配置/路由表热更新、读 QPS 极高 → **`arc-swap`**
