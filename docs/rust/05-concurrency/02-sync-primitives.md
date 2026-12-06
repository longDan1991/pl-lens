# 5.2 共享状态与同步原语

> **对应原书**：Ch 16.3（Shared-State Concurrency）与 `std::sync` 实战补强

**核心结论**：多线程共享可变状态是 [4.3 智能指针](/rust/04-memory/03-smart-pointers) 正交组合的跨线程延伸——**外层用 `Arc<T>` 管共享所有权，内层用同步原语管安全修改**。而揭开底层真相，**Rust 里的所有锁（`Mutex`、`RwLock`、`OnceLock`）与进程内通道，全都建立在同一套双层底座之上：`Atomic*`（CPU 硬件原子层）+ `futex`（OS 挂起层）**。

---

## 一、底层总览：所有锁都建在 `Atomic*` 之上

多线程同步按等待发生的位置，清晰地分为两个物理层级：

| 层级 | 核心机制 | 耗时尺度 | 典型原语 |
|---|---|---|---|
| **硬件层（无锁）** | CPU 原子指令（x86 `LOCK XADD`/`CMPXCHG`、ARM `LDADDAL`）+ MESI 缓存行独占 | **10–50 纳秒**（零系统调用） | `Atomic*` |
| **OS 内核层（挂起）** | 用 1 个 `AtomicU32` 状态字当门卫；抢不到时通过 Linux `futex_wait` 移出 CPU 队列休眠（0% CPU） | **微秒～毫秒级** | `Mutex`、`RwLock`、`OnceLock`、`mpsc` |

---

## 二、`Atomic*` 与内存序 `Ordering`

### 1. 为什么不用 `futex` 也能在“线程数 > CPU 核数”时保证安全？

普通 `counter += 1` 编译为 `LOAD → ADD → STORE` 三条独立指令，多线程交错或中途被 OS 抢占都会丢更新。`Atomic*` 并非绕开了 OS 线程调度，而是把同步压进了**单条硬件指令**：

- **多核真正并行**：CPU 通过 **MESI 缓存一致性协议**锁死这 64 字节缓存行（Cache Line）几十纳秒，硬件层强行串行化，其他核在流水线短暂停顿后立刻看到最新值。
- **同核分时抢占**：OS 时钟中断只能在**两条指令的边界**切换线程，绝不可能把单条原子指令劈成两半；即便在多步 CAS 循环中途被切走，线程也没持有任何锁，回来重读重试即可。

### 2. 标准库全部 12 个稳定 `Atomic*` 类型

不能只提供一个 `AtomicUsize`：一方面要控制缓存密度（布尔标志只需 1B 而非 8B），另一方面要保证跨平台确定位宽（如 32 位设备上存 64 位时间戳）及保留裸指针来源语义：

| 类别 | 具体类型（`std::sync::atomic`） | 宽度 |
|---|---|---|
| **布尔** | `AtomicBool` | 1B |
| **无符号整数** | `AtomicU8`、`AtomicU16`、`AtomicU32`、`AtomicU64`、`AtomicUsize` | 1B / 2B / 4B / 8B / 指针宽 |
| **有符号整数** | `AtomicI8`、`AtomicI16`、`AtomicI32`、`AtomicI64`、`AtomicIsize` | 1B / 2B / 4B / 8B / 指针宽 |
| **裸指针** | `AtomicPtr<T>` | 指针宽 |

> 标准库没有 `AtomicF32`/`AtomicF64`（确需时用 `f32::to_bits()` 转 `u32` 放进 `AtomicU32` 做 CAS）。

### 3. `Ordering` 内存序：为什么读写要传第二个参数？

原子指令只保**当前变量自身**不被劈开，但管不住编译器和弱内存序 CPU（如 ARM64）对**周围其他普通变量**的乱序重排。所有 `Atomic*` 共用枚举 `std::sync::atomic::Ordering` 控制内存屏障方向（传错方向会在运行期 `panic!`）。

不用死背规则表，直接用**「寄快递」**理解词义，方向自然记住：

- **`Release`（封箱发货 → 仅用于写 `store`）**：我**前面**的所有普通写入绝不许排到我后面，打包刷给其他核可见。
- **`Acquire`（拆箱收货 → 仅用于读 `load`）**：我**后面**的所有普通读取绝不许排到我前面，保证看到对方打包的数据。
- **`AcqRel`（先收再发 → 仅用于读-改-写 RMW）**：如 `fetch_add`/`swap`/`compare_exchange`，同时具备两者。
- **`Relaxed`（只管自己 → 全方法可用）**：不加屏障，只保当前原子变量自身不丢更新。
- **`SeqCst`（全局总序保底 → 全方法可用）**：最强、最安全，ARM 上硬件屏障开销略高。

```rust
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread;

// 1. 孤立计数器：与周围其他变量无关 -> Relaxed
static HITS: AtomicUsize = AtomicUsize::new(0);
fn record_hit() {
    HITS.fetch_add(1, Ordering::Relaxed);
}

// 2. 跨线程发布配套数据 -> Release（写端）配对 Acquire（读端）
static PAYLOAD: AtomicUsize = AtomicUsize::new(0);
static READY: AtomicBool = AtomicBool::new(false);

fn demo_release_acquire() {
    let w = thread::spawn(|| {
        PAYLOAD.store(42, Ordering::Relaxed);
        READY.store(true, Ordering::Release); // 封箱发出：确保 42 先可见
    });
    let r = thread::spawn(|| {
        while !READY.load(Ordering::Acquire) { // 拆箱收货：看到 true 必见 42
            std::hint::spin_loop();
        }
        assert_eq!(PAYLOAD.load(Ordering::Relaxed), 42);
    });
    w.join().unwrap();
    r.join().unwrap();
}
```

**3 行选型决策树**：
1. 只是孤立计数、打点、停机开关 → **`Relaxed`**；
2. 写完一堆数据后改标志通知另一线程去读 → 写 **`Release`**、读 **`Acquire`**；
3. 拿不准或多原子变量互相依赖 → 全写 **`SeqCst`** 保底。

---

## 三、`Mutex<T>`：通用默认首选

### 1. 底层实现：一个 `AtomicU32` + `futex`

Rust 1.62+ 在 Linux 下的 `Mutex` 核心仅靠一个 4 字节 `AtomicU32` 状态字（`0` 未锁、`1` 已锁无人等、`2` 已锁有人睡）：
- **无竞争热路径（几纳秒、零系统调用）**：加锁执行 `CAS(0 -> 1)` 直接进门；解锁 `swap(0)` 发现旧值是 `1` 直接离开。
- **有竞争慢路径**：抢锁失败后短暂自旋，仍拿不到就把状态置为 `2` 并调 `futex_wait(&state, 2)` 交出 CPU 休眠；解锁时看到旧值为 `2` 再调 `futex_wake` 精准叫醒等待者。

### 2. RAII 守卫、锁中毒与死锁防线

与其他语言把“锁”和“数据”分开不同，Rust 的 **`Mutex<T>` 直接把数据 `T` 关在里面**——不先 `.lock()` 拿到守卫 `MutexGuard<'_, T>`，语法上碰不到内部数据；守卫离开作用域自动 `Drop` 解锁。

```rust
use std::sync::{Arc, Mutex};

fn push_item(buf: &Arc<Mutex<Vec<i32>>>, v: i32) {
    {
        let mut guard = buf.lock().unwrap();
        guard.push(v);
    } // 守卫在此立刻释放，绝不把 I/O 或外部回调放进临界区
}
```

- **锁中毒（Lock Poisoning）**：某线程持锁期间 `panic!` 时，内部数据可能处于改了一半的脏态。后续线程 `.lock()` 会收到 `Err(PoisonError)`——默认 `.unwrap()` 快速传播故障；若确认可清理回滚，可用 `poisoned.into_inner()` 取回守卫恢复。
- **不可重入自死锁**：标准库 `Mutex` 不可重入，同一线程对同一把锁连续 `.lock()` 两次会当场卡死。
- **AB-BA 双锁死锁破环**：同时申请两把锁（如账户 A ↔ B 转账）时，若线程 1 锁 `A→B`、线程 2 锁 `B→A` 必然成环死锁。**工程铁律：按全局固定序加锁**（例如永远先锁 `id` 较小的账户，从数学上消灭循环等待，同时特判 `from.id == to.id` 防自锁）。

---

## 四、`RwLock<T>`：为什么实战主力仍是 `Mutex`？

`RwLock<T>` 把 Rust 的“多读（多个 `&T`）或一写（单个 `&mut T`）”搬到了多线程运行期：允许任意多读线程同时持 `read()`，写线程 `write()` 独占排斥所有读写。

```rust
use std::collections::HashMap;
use std::sync::{Arc, RwLock};

let routes = Arc::new(RwLock::new(HashMap::from([("/health", "ok")])));
{
    let map = routes.read().unwrap(); // 多线程可并行读
    assert_eq!(map.get("/health"), Some(&"ok"));
}
{
    let mut map = routes.write().unwrap(); // 独占写
    map.insert("/metrics", "prom");
}
```

直觉上 `RwLock` 似乎完胜 `Mutex`，但实战中 **90% 的场景默认仍应选 `Mutex<T>`**，因为区分读写带来了三笔隐藏代价：
1. **读锁也要“写”内存**：每次 `read()` 都必须原子递增内部读者计数，多核高频并发读时该缓存行在各核间疯狂乒乓失效（**Cache Line Bouncing**），吞吐反而不如 `Mutex`。
2. **状态机更重且有写饥饿风险**：临界区仅几十纳秒时，还没赚回并发读红利就先亏在锁开销上。
3. **同线程“读升写”直接自死锁**：手里攥着 `read()` 守卫又调 `write()` 会永久卡死。

**选型红线**：默认一律用 `Mutex<T>`；只有**读远多于写 + 单次读耗时较长（微秒～毫秒级）**时才压测换 `RwLock<T>`；读极多写极少的全局配置热更新直接换无锁快照替换 `arc-swap`（见 [5.3](/rust/05-concurrency/03-concurrency-crates)）。

---

## 五、`OnceLock<T>` 与 `LazyLock<T>`：只锁“出生那一刻”

两者是 4.3 `OnceCell<T>` 的多线程版：进程级只初始化一次，之后永久只读。

- **只写一次为什么还需要“锁”？** 竞争恰恰爆发在**首次初始化的那一瞬间**（如 100 个线程同时首次读取配置）。内部通过 `AtomicU8` 状态（未初始化 / 初始化中 / 已完成）+ `futex` 保证仅 1 个线程执行初始化闭包，其余线程挂起等待；一旦翻转为“已完成”，**此后终身只需一次 `Acquire` 原子加载即可直接返回 `&T`——全程零锁、零守卫**。

```rust
use std::collections::HashMap;
use std::sync::{LazyLock, OnceLock};

// 1. OnceLock：初值依赖运行期外部输入（CLI 参数、配置文件）
static DB_URL: OnceLock<String> = OnceLock::new();
fn init_db(url: String) { DB_URL.set(url).expect("only once"); }

// 2. LazyLock（Rust 1.80+ 稳定）：初始化逻辑在声明处写死，首次访问自动触发
static STATUS: LazyLock<HashMap<u16, &'static str>> = LazyLock::new(|| {
    HashMap::from([(200, "OK"), (404, "Not Found")])
});
```

---

## 六、延伸视角与配套实验

- **从内存锁到数据库事务与队列串行化**：进程内的 `Mutex` / `CAS` 对应数据库的悲观行锁（`FOR UPDATE`）与乐观锁（`version`），而单线程 `mpsc` 队列串行化（Actor / Redis 模式）虽能彻底消除锁与死锁，却替代不了事务的崩溃回滚（Undo Log）与断电持久（WAL）。完整架构拆解见 [编程通识 03：事务与并发控制](/cs/03-transactions-and-concurrency-control)。
- **配套实验（`labs/concurrency/`）**：

```bash
cd labs/concurrency
cargo run --bin lab3_mutex_poison_deadlock  # Mutex vs Atomic、锁中毒恢复与 AB-BA 死锁规避
```
