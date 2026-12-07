# Linux 专书

从硬件与内核交界处理解现代 Linux 的运行机制：虚拟内存、进程调度、I/O 多路复用与系统调用。

本专书与 [Rust 专书](/rust/)、[PL 总书](/pl/) 互为底层支撑，让上层语言的所有权、栈/堆与异步模型全部落回真实的操作系统事实。

---

## 目录

| 篇目 | 核心内容 | 状态 |
|---|---|---|
| [01 内存全链路：从 DRAM 电容到 Linux VMA](/linux/01-memory-hardware-to-vma) | 1T1C 硬件、64B 突发与 Cache Line、CPU MMU/TLB/Page Fault、`W^X`、进程抽象模型与现代 Linux VMA 真相 | 已发布 |
| [02 进程、线程与调度器](/linux/02-process-thread-scheduler) | Linux `task_struct` 与 `clone()`、跨 OS 内核模型、CFS/EEVDF 调度、上下文切换代价与 `futex` 挂起本质 | 已发布 |
| [03 I/O 多路复用：从 `select` 到 `io_uring`](/linux/03-io-multiplexing) | 用户态/内核态与 `fd`、C10K、硬件中断与 `wait_queue`、`select`/`poll`/`epoll`/`io_uring` 演进与高频挂起优化 | 已发布 |
