# 编程通识

独立于具体编程语言的底层计算机科学通识：字符编码、经典数据结构工业实现、网络与并发基础等。

各门语言专书（Rust / C++ / Go / Python）遇到跨语言通用的底层原理时，不再重复科普，统一收敛至此并相互链接。

---

## 目录

| 篇目 | 核心内容 | 状态 |
|---|---|---|
| [01 字符编码：Unicode 与 UTF-8](/cs/01-unicode-and-utf8) | 码点 / 标量值 / 字形簇、UTF-8 高位自同步标签、完整二进制拆解与 O(1) 边界判断 | 已发布 |
| [02 哈希表底层：开放寻址、SwissTable 与 HashDoS](/cs/02-hashmap-swisstable-hashdos) | Hash 映射原理、拉链 vs 开放寻址与墓碑、SwissTable 控制区 + SIMD、HashDoS 防御 | 已发布 |
| [03 事务与并发控制](/cs/03-transactions-and-concurrency-control) | 从进程内双锁到 ACID（Undo Log / WAL）、悲观锁/乐观锁/MVCC 映射、AB-BA 行锁死锁与队列串行化边界 | 已发布 |
