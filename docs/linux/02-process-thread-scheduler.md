# 02 进程、线程与调度器

**核心结论**：教科书常说“进程是资源分配的最小单位，线程是 CPU 调度的最小单位”，这句话在 Windows / macOS 内核里是字面成立的；但在 **Linux 内核眼里，根本没有“进程”和“线程”两种截然不同的对象**——它们都是同一个结构体 `struct task_struct`，唯一区别在于创建时共享了多少资源。

---

## 一、Linux 如何划分进程与线程？

### 1. 万物皆 `task_struct`：`fork()` 与 `pthread_create()` 的统一入口

在 Linux 中，无论是创建进程（`fork`），还是创建线程（`pthread_create`，Rust `std::thread::spawn` 底层），最终都走同一个系统调用 **`clone()`**，区别仅在于传入的资源共享标志位：

- **创建进程**：不共享内存空间与资源表。内核分配新的 `task_struct`，复制页表（采用写时复制 COW，详见 [01 内存全链路](/linux/01-memory-hardware-to-vma)）、复制文件描述符表与信号处理表。
- **创建线程**：传入 `CLONE_VM | CLONE_FILES | CLONE_FS | CLONE_SIGHAND | CLONE_THREAD`。内核同样分配新的 `task_struct`，但直接把内部指针指向父任务的同一份内存空间（`mm_struct`）与文件描述符表（`files_struct`）。

> **命名细节**：Linux 内核把每个 `task_struct` 自己的编号叫 `pid`（用户态通过 `gettid()` 查看）；而把同一线程组的组长编号叫 `tgid`（Thread Group ID，用户态 `getpid()` 返回的其实是 `tgid`）。

### 2. 同进程线程：哪些共享，哪些私有？

- **进程内共享**：虚拟地址空间（堆、全局变量、代码段，即 `mm_struct`）、文件描述符表（`files_struct`）、信号处理函数、工作目录、进程 PID（`tgid`）。正因共享同一份堆地址空间，多线程才能直接共享指针（同时也必须借助 [Rust 5.2 同步原语](/rust/05-concurrency/02-sync-primitives) 防止数据竞争）。
- **线程私有**：用户栈（Linux 默认通常 8 MB）、内核栈（8–16 KB）、CPU 寄存器上下文（`PC` / `SP` / 通用寄存器）、线程局部存储（TLS）、调度优先级与内核 `pid`。

---

## 二、横向对比：Linux vs Windows vs macOS

不同操作系统内核对进程与线程的建模差异直接影响了各自的工程生态：

| 维度 | Linux | Windows（NT 内核） | macOS（XNU 内核） |
|---|---|---|---|
| **内核建模** | 统一 `task_struct`（LWP），靠指针共享区分 | 严格分离：`EPROCESS`（资源容器）+ `ETHREAD`（调度实体） | 双层混合：底层 Mach 分离 `task`/`thread`，上层 BSD 叠 `proc` |
| **创建进程开销** | 极低（`fork` + COW 页表复制） | 较高（`CreateProcess` 从零构建地址空间与句柄表） | 中等（现代工程推荐 `posix_spawn`） |
| **调度实体** | `task_struct` | `KTHREAD` / `ETHREAD` | Mach `thread` |

---

## 三、Linux 调度器：从 CFS 到 EEVDF

Linux 调度器只认 `task_struct`（即线程），按调度类从高到低依次决策：

1. **Deadline（`SCHED_DEADLINE`）**：EDF 最早截止时间优先，用于硬实时控制。
2. **Real-Time（`SCHED_FIFO` / `SCHED_RR`）**：固定静态优先级，直接抢占普通任务。
3. **Fair（`SCHED_NORMAL`，99% 业务线程）**：
   - **Linux 6.6 之前（CFS 完全公平调度器）**：用红黑树按 `vruntime`（虚拟运行时间）排序，总是优先挑跑得最少的任务。
   - **Linux 6.6 起（EEVDF 最早合格虚拟截止时间优先）**：在公平基础上引入虚拟截止时间与时间片请求，显著降低交互式与短时 I/O 任务的延迟抖动。

### 1. 上下文切换：为什么切线程比切进程快？

无论是时间片耗尽被时钟中断抢占，还是线程主动阻塞让出 CPU，内核执行 `context_switch()` 时都会保存/恢复寄存器与内核栈；两者的核心性能分水岭在于**地址空间是否变化**：

- **同进程切线程（共享 `mm_struct`）**：**无需切换页表基址寄存器（x86 `CR3` / ARM `TTBR0`）**，TLB 页表缓存保持命中，热点 L1/L2 Cache 惩罚极小。
- **跨进程切线程（不同 `mm_struct`）**：必须切换页表基址寄存器，引发旧进程 TLB 失效（现代 CPU 虽有 PCID/ASID 缓解）及严重的 L1/L2 Cache 冲刷，间接开销可达数微秒。

### 2. 多核扩展：Per-CPU 运行队列与负载均衡

为避免几十上百个 CPU 核心争抢同一把全局调度锁，Linux 为每个逻辑核维护私有的运行队列（`struct rq`）：
- **缓存亲和性（Cache Affinity）**：线程被唤醒时优先放回上次运行的核心，尽量复用热 Cache。
- **周期性负载均衡**：空闲核心会定期检查其他核与 NUMA 节点的队列深度，主动把过载核上的任务迁移过来执行。

---

## 四、线程“挂起”的物理本质：`futex` vs 忙等

写并发程序时，一个常见疑惑是：**程序不是从上到下依次执行指令吗，调用 `rx.recv()` 或 `mutex.lock()` 时，线程凭什么能停在那一行“等着”还不占 CPU？**

本质在于线程主动发起了一次**系统调用（Linux 下是 `futex_wait`）**，把控制权交还给了内核调度器：

1. **主动交权**：用户态代码发现队列为空或锁被占用，执行 `syscall` 进入内核态。
2. **冻结现场**：内核将当前线程的下一条指令地址（`PC`）、栈指针（`SP`）与通用寄存器保存进 `task_struct`。
3. **移出运行队列**：内核将该线程状态从 `RUNNING` 改为 `SLEEPING`，摘出 CPU 运行队列并挂到目标地址的等待队列上，随即将 CPU 切给其他线程——此时被挂起线程 **CPU 占用率为 0%**。
4. **精准唤醒**：当生产者写入数据或持锁者解锁时，发起 `futex_wake`，内核把沉睡线程放回运行队列；轮到它上核时恢复寄存器与 `PC`，从刚才停住的那一条指令**无缝继续往下跑**。

### 辨析：为什么上层代码里的 `while True` 往往并不吃 CPU？

在 Python / Go / Rust 服务端代码中经常见到 `while True` / `loop` 循环，它是否空转完全取决于循环体内有没有阻塞型 OS 原语：

- **阻塞式循环（0% CPU）**：循环内调用了 `rx.recv()`、`queue.get()`、`sock.recv()` 或 `epoll_wait`。无事件时线程被内核挂起休眠，有事件才唤醒执行一轮。
- **空转忙等（100% 占满单核）**：纯用户态写 `while !ready {}` 且不让出 CPU，核心每秒空转数亿次；仅适用于几百纳秒级的极短自旋退避（配合 `std::hint::spin_loop()`）。

---

## 五、接回上层语言并发模型

理解了 OS 层的 `task_struct`、`futex` 与切换代价，就能直接看清 [Rust 5.1 线程模型](/rust/05-concurrency/01-threads) 与第 6 章异步运行时的物理边界：

- **1:1 OS 线程（`std::thread`）**：每次创建对应一个内核 `task_struct` 与 MB 级栈，适合线程数 ≈ CPU 核数的 **CPU 密集并行**。
- **M:N 用户态异步（`tokio`）**：只开 N 个 OS 线程吃满多核，将十万级 I/O 请求编译为几十字节的无栈状态机，在用户态协作切换，避开内核态陷入、页表切换与 MB 级栈内存开销。
