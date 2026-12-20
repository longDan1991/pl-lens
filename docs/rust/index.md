# Rust 专书

基于官方 [The Rust Programming Language（2024 Edition）](https://doc.rust-lang.org/book/) 精炼重构。

Rust 不是凭空发明了一堆古怪语法，而是拿过去四十年系统编程与应用开发里反复踩的坑，逐一给出了一套自洽的编译期答卷。翻开本书前，先看清它到底在回答哪些真问题。

---

## 一、Rust 回答了哪些架构与安全级问题？

- **内存管理**：手动 `malloc/free` 漏洞百出，GC 带来停顿与内存膨胀 → 用**编译期唯一所有权 + 作用域结束确定性 `Drop`**，在无 GC 的前提下消灭悬垂指针与二次释放（`5.1–5.4`）。
- **空值问题**：`null`/`nil` 导致运行期空指针崩溃 → 取消 `null`，用 **`Option<T>` + 穷尽匹配**把空值处理强制前移到编译期（`3.2`）。
- **面向对象困境**：深度实现继承带来脆弱基类与隐式耦合 → 放弃实现继承，把数据与行为解耦，用 **Trait 组合 + `dyn Trait` 动态分发**重塑多态（`4.3`、`8.3`）。
- **错误处理**：异常 `try/catch` 隐式跳转、错误码容易被静默忽略 → 明确区分不可恢复的 `panic!` 与预期失败 **`Result<T, E>`**，把失败路径写进类型签名（[8.1](/rust/08-abstractions/01-error-handling)）。
- **并发安全**：多线程数据竞争靠人脑记锁、线上偶现玄学崩溃 → 把「共享不可变 / 独占可变」与 **`Send` / `Sync`** 推广到线程边界，让数据竞争直接变成编译错误（`6.1`）。
- **抽象与性能的对立**：高层抽象（泛型、闭包、迭代器）通常伴随装箱、虚表或 GC 开销 → **泛型单态化 + 零成本抽象**，高层代码编译后等价于手写底层循环（`4.2`、`8.2`）。
- **异步与运行时绑定**：有栈协程强绑定重型运行时，嵌入式与低延迟场景用不了 → **`Future` 无栈状态机 + 语言层不内置运行时**，调度器交由生态按需插拔（`7.1–7.2`）。
- **底层控制与安全边界**：C/C++ 全程裸奔，托管语言又彻底禁止底层操作 → 用 **`unsafe`** 划出显式隔离带，将不变量收口在极小范围内，对外暴露安全抽象（`9.1`）。
- **语言版本演进**：C++ 历史包袱甩不掉，Python 2→3 撕裂生态 → **Crate 编译隔离 + Edition 仅限前端降级 + 6 周发布列车**，在不分裂生态的前提下持续演进（[附录 2](/rust/appendix/02-version-governance)）。

---

## 二、Rust 回答了哪些工程与编程手感问题？

- **作用域与面向表达式**：过去为了给变量赋值，常要先声明空可变变量再在分支里改写 → `{}`、`if`、`match`、`loop` 都是表达式，**变量可直接接住作用域的最终返回值**（[2.1](/rust/02-concepts/01-basics)）。
- **可变性与命名污染**：变量默认可变易被远处误改，多步清洗数据又被迫起 `x_str`/`x_num` → **默认不可变 + 同名 `let` 遮蔽（Shadowing）**，转换完立刻锁回不可变（[2.1](/rust/02-concepts/01-basics)）。
- **隐式转换与静默溢出**：整数隐式提升、静默截断与溢出埋雷 → **拒绝隐式数值转换**，Debug 期溢出直接 panic，逼你在 `checked` / `saturating` / `wrapping` 中显式表态（[2.1](/rust/02-concepts/01-basics)）。
- **非法状态可被构造**：靠注释和运行期 `if` 校验合法状态，漏一个分支就出 Bug → **代数数据类型（`struct` + `enum`）+ Type-State**，让非法状态在类型层无法构造（`3.2`、`8.3`）。
- **字符串与编码乱象**：`\0` 结尾字节数组越界、编码混乱导致乱码与漏洞 → `String`/`&str` **强约束合法 UTF-8**，并显式区分字节、`char` 与系统原生路径（`3.3`）。
- **工具链碎片化**：构建系统、包管理、格式化与测试框架各自为战 → 官方一统 **`rustup` + `cargo` + 内置测试 + `rustfmt`/`clippy`**，开箱即用（[1.1](/rust/01-toolchain/01-cargo-and-editions)、`10.1–10.2`）。

---

## 三、全书目录（10 模块 + 附录）

> 跨语言横向对比统一归入 [PL 总书](/pl/)，本书专注 Rust 本身的心智模型与回查速览。

| 模块 | 篇目 | 对应原书 | 状态 |
|---|---|---|---|
| **1. 工具链** | [1.1 工具链与 Cargo](/rust/01-toolchain/01-cargo-and-editions) | Ch 1 | 已发布 |
| **2. 通用概念** | [2.1 变量与控制流](/rust/02-concepts/01-basics) | Ch 3 | 已发布 |
| **3. 数据建模** | [3.1 结构体与方法](/rust/03-data-modeling/01-structs) · [3.2 枚举与匹配](/rust/03-data-modeling/02-enums) · [3.3 集合与字符串](/rust/03-data-modeling/03-collections) | Ch 5, 6, 8 | 已发布（3.1–3.2 待重切） |
| **4. 类型系统** | [4.1 类型演进与类型观](/rust/04-type-system/01-evolution-and-bounds) · [4.2 Rust 类型全景与泛型](/rust/04-type-system/02-types-and-generics) · [4.3 Trait 行为契约](/rust/04-type-system/03-traits) · [4.4 类型转换](/rust/04-type-system/04-type-conversions) | Ch 10.1–10.2, 20.2–20.3 | 已完成 |
| **5. 内存管理** | [5.1 所有权与 Drop](/rust/05-memory/01-ownership) · [5.2 借用与切片](/rust/05-memory/02-borrowing) · [5.3 智能指针](/rust/05-memory/03-smart-pointers) · [5.4 生命周期](/rust/05-memory/04-lifetimes) | Ch 4, 15, 10.3 | 已发布 |
| **6. 多线程** | [6.1 线程模型与通道](/rust/06-concurrency/01-threads) · [6.2 共享状态与同步原语](/rust/06-concurrency/02-sync-primitives) · [6.3 并发常用第三方库](/rust/06-concurrency/03-concurrency-crates) | Ch 16 + 生态 | 已发布 |
| **7. 异步** | [7.1 异步演进与无栈状态机](/rust/07-async/01-async-model) · [7.2 运行时、Waker 与 Pin](/rust/07-async/02-future-pin) · [7.3 Tokio 用法与实战](/rust/07-async/03-tokio-runtime) | Ch 17 + Tokio | 已发布 |
| **8. 高阶抽象与表达力** | [8.1 错误处理与失败建模](/rust/08-abstractions/01-error-handling) · [8.2 闭包与迭代器](/rust/08-abstractions/02-functional) · [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch) · 8.4 宏与元编程 | Ch 9, 13, 18, 20.4–20.5 | 8.1–8.3 已发布 |
| **9. Unsafe 与底层边界** | 9.1 Unsafe、内存边界与 FFI · 9.2 标准库与编译器边界 | Ch 20.1 + 扩展专题 | 待写 |
| **10. 工程组织与工具箱** | 10.1 模块、Crate 与 Workspace · 10.2 测试、检查与构建调优 · 10.3 常用标准库与高频 Crate | Ch 7, 11, 14, App D + 生态 | 待写 |
| **附录** | 附录 1 速查表 · [附录 2 Rust 版本治理](/rust/appendix/02-version-governance) | App A–C, E, G | 附录 2 已发布 |
