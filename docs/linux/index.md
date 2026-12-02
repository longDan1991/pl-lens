# Linux 专书

从硬件与内核交界处理解现代 Linux 的运行机制：虚拟内存、进程调度、I/O 多路复用与系统调用。

本专书与 [Rust 专书](/rust/)、[PL 总书](/pl/) 互为底层支撑，让上层语言的所有权、栈/堆与异步模型全部落回真实的操作系统事实。

---

## 目录

| 篇目 | 核心内容 | 状态 |
|---|---|---|
| [01 内存全链路：从 DRAM 电容到 Linux VMA](/linux/01-memory-hardware-to-vma) | 1T1C 硬件、64B 突发与 Cache Line、CPU MMU/TLB/Page Fault、`W^X`、进程抽象模型与现代 Linux VMA 真相 | 已发布 |
