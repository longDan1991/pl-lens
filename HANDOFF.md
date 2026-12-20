# PL Lens Rust 专书重构交接文档

> 交接时间：2026-12-20  
> 仓库路径：`pl-lens/`（远程 `origin/master`，GitHub Pages 自动部署：https://longdan1991.github.io/pl-lens/）

---

## 一、当前项目全景与已完成进度

本仓库为单仓多书知识库，当前已建 **7 个顶栏书目**：

| 书目 | 路径 | 当前进度 | 定位 |
|---|---|---|---|
| **PL 总书** | `docs/pl/` | `0.1`、`0.2`、`0.3 编译器与 LLVM` 已发布 | 跨语言横向对比与低延迟系统主线 |
| **Rust 专书** | `docs/rust/` | **已发布 21 篇**（已重整为 10 模块 + 附录） | 基于官方 *The Rust Programming Language (2024 Edition)* 精炼重构 |
| **Linux 专书** | `docs/linux/` | `01 内存全链路`、`02 进程、线程与调度器`、`03 I/O 多路复用` 已发布 | 硬件与操作系统内核交界层 |
| **编程通识** | `docs/cs/` | `01 Unicode 与 UTF-8`、`02 哈希表与 HashDoS`、`03 事务与并发控制` 已发布 | 跨语言通用底层计算机科学通识 |
| **C++ / Go / Python 专书** | `docs/{cpp,go,python}/` | 仅概览占位 | 规划中 |

### Rust 专书已发布篇目（21 篇）

- **模块 1–2**：`1.1 工具链与 Cargo`、`2.1 变量与控制流`
- **模块 3（数据建模）**：`3.1 结构体与方法`（待与 `3.2` 重切）、`3.2 枚举与匹配`（待独立模式匹配）、`3.3 集合与字符串`
- **模块 4（类型系统）**：`4.2 泛型与 Trait（待拆）`（暂存于 `04-type-system/04-generics-traits.md`）、`4.4 类型转换`
- **模块 5（内存管理）**：`5.1 所有权与 Drop`、`5.2 借用与切片`、`5.3 智能指针`、`5.4 生命周期`
- **模块 6（多线程）**：`6.1 线程模型与通道`、`6.2 共享状态与同步原语`、`6.3 并发常用第三方库`
- **模块 7（异步）**：`7.1 异步演进与无栈状态机`、`7.2 运行时、Waker 与 Pin`、`7.3 Tokio 用法与实战`
- **模块 8（高阶抽象与表达力）**：`8.1 错误处理与失败建模`、`8.2 闭包与迭代器`（commit `6db68ea`）、`8.3 OOP 与动态分发`（commit `200de87`）
- **附录**：`附录 2 Rust 版本治理`

### 配套 Labs 清单（`pl-lens/labs/`）

- `labs/smart-pointers/`（5.3 智能指针配套）：`lab1_refcell`、`lab2_rc_refcell`、`lab3_weak`、`lab4_event_bus`
- `labs/concurrency/`（6.1–6.2 多线程配套）：4 个多线程 / 通道 / 锁与死锁对比实验
- `labs/async-rust/`（7.3 Tokio 配套）：`lab1_tokio_pitfalls`（4 合 1 高危排雷）、`lab2_fanout_limit_timeout`（`JoinSet` + `Semaphore` + `timeout` 聚合模板）、`lab3_mini_tcp_chat`（端到端 TCP 广播服务器）
- `labs/error-handling/`（8.1 错误处理配套）：`lab1_api_error_codes`（内层 `anyhow` + Axum 边界层 `thiserror` `AppError` / `ErrorCode` / `IntoResponse` 脱敏映射实战）
- `labs/oop-dispatch/`（8.3 OOP 与动态分发配套）：`lab1_mini_dom`（组合树重构极简 DOM、`enum` + `Box<dyn Renderable>` + 合并 Supertrait `Interactive` + 胖指针尺寸验证 + `where Self: Sized` / `+ 'a` 坑）、`lab2_typestate`（订单 Type-State 状态机 + `PhantomData<State>` 零开销验证 + 异构集合退回 `enum` 对照）
- `labs/rust-basics/`：用户本地个人练习目录，**提交时严禁误提交 `labs/rust-basics/src/main.rs`**

---

## 二、新目录架构与待办清单（10 模块 + 附录）

已拍板的结构调整：
1. 原「模块 3 复合类型与抽象」拆为 **「3. 数据建模」** 与独立的 **「4. 类型系统」**（置于内存管理之前，彻底消除前后欠账）。
2. 「数据建模」内原 `结构体与方法` + `枚举与匹配` 后续调整为 **`3.1 结构体与枚举`** + **`3.2 模式匹配`**（先标记待做，暂不动正文）。
3. 原 `7.4 高级类型与元编程` 解耦：**高级类型与关联类型并入「4. 类型系统」**，**`宏与元编程` 独立成篇**放在「8. 高阶抽象与表达力」。
4. 原模块 4–9 整体顺延为模块 5–10。

### 完整目录映射

| 新模块 | 篇目与目标路径 | 状态 / 来源 |
|---|---|---|
| **1. 工具链** | `1.1 工具链与 Cargo` (`01-toolchain/01-cargo-and-editions.md`) | 已发布 |
| **2. 通用概念** | `2.1 变量与控制流` (`02-concepts/01-basics.md`) | 已发布 |
| **3. 数据建模** | `3.1 结构体与枚举`（现 `03-data-modeling/01-structs.md`，待重切）<br>`3.2 模式匹配`（现 `03-data-modeling/02-enums.md`，待独立并合入守卫/`@`/可反驳性）<br>`3.3 集合与字符串` (`03-data-modeling/03-collections.md`) | 已迁移 / `3.1–3.2` 待重切 |
| **4. 类型系统** | `4.1 类型演进与基础边界` (`04-type-system/01-evolution-and-bounds.md`)<br>`4.2 泛型与编译期单态化` (`04-type-system/02-generics.md`)<br>`4.3 Trait 行为契约` (`04-type-system/03-traits.md`)<br>`4.4 类型转换` (`04-type-system/04-type-conversions.md`) | `4.1` 待写；`4.2/4.3` 待由 `04-generics-traits.md` 拆分；`4.4` 已迁移 |
| **5. 内存管理** | `5.1 所有权与 Drop` / `5.2 借用与切片` / `5.3 智能指针` / `5.4 生命周期` (`05-memory/`) | 已迁自原 `04-memory/` |
| **6. 多线程** | `6.1 线程模型与通道` / `6.2 共享状态与同步原语` / `6.3 并发常用第三方库` (`06-concurrency/`) | 已迁自原 `05-concurrency/` |
| **7. 异步** | `7.1 异步演进与无栈状态机` / `7.2 运行时、Waker 与 Pin` / `7.3 Tokio 用法与实战` (`07-async/`) | 已迁自原 `06-async/` |
| **8. 高阶抽象与表达力** | `8.1 错误处理与失败建模` / `8.2 闭包与迭代器` / `8.3 OOP 与动态分发` (`08-abstractions/`)<br>**`8.4 宏与元编程`** (`08-abstractions/04-macros.md`) | `8.1–8.3` 已发布<br>`8.4` 待写（T1） |
| **9. Unsafe 与底层边界** | **`9.1 Unsafe、内存边界与 FFI`** (`09-low-level/01-unsafe-ffi.md`)<br>**`9.2 标准库与编译器边界`** (`09-low-level/02-std-and-compiler.md`) | 待写（T0 / T1） |
| **10. 工程组织与工具箱** | **`10.1 模块、Crate 与 Workspace`** (`10-engineering/01-modules-workspace.md`)<br>**`10.2 测试、检查与构建调优`** (`10-engineering/02-testing-and-build.md`)<br>**`10.3 常用标准库与高频 Crate`** (`10-engineering/03-std-and-utils.md`) | 待写（T1 / T1–T2 / T1） |
| **附录** | **`附录 1 速查表`** (`appendix/01-reference.md`)<br>`附录 2 Rust 版本治理` (`appendix/02-version-governance.md`) | 附录 1 待写（T2）<br>附录 2 已发布 |

### 新「4. 类型系统」模块已确立的内容边界

- **演进主线**：裸比特 → C 物理标签 → 静态/动态分叉（运行期值标签 vs 编译期检查）→ 现代合流 → Rust 把内存大小/所有权/控制流编进类型系统。
- **泛型 vs Trait 拆分**：
  - 泛型 = 编译期「类型级函数」，纯粹解决**形状复用**（不关心 `T` 能干什么）；
  - Trait = 对**类型**的分类/能力契约（本身不是数据类型，加 `dyn` 才投影为按行为定义的特殊 DST 类型）。
- **`type` 的落位**：Trait 外部 `type` 别名只在 `4.1` 结合 Newtype 两句带过；Trait 内部关联类型（`type Item` / `type Output`，服务于接口定义方与通用调用方）合并进 `4.3 Trait 行为契约`，**不做“关联类型 vs 泛型”硬对比**。
- **类型大小与值域谱系（收束到 `4.1`）**：`DST`（`str`/`[T]`，对 `dyn Trait` 点到为止）→ `Sized` → `ZST`（`()`、单元结构体、`PhantomData`）→ Never 类型 `!`。

### 待执行优先级

1. **完成「4. 类型系统」4 篇**（新增 `4.1`，将现有 `04-generics-traits.md` 拆为 `4.2 泛型` + `4.3 Trait` 并补齐关联类型/默认泛型/UFCS）。
2. **T0：`9.1 Unsafe、内存边界与 FFI`**（配 Miri 抓 UB 小 Lab）。
3. **T1：`8.4 宏与元编程`**、`9.2 标准库与编译器边界`、`10.1 模块、Crate 与 Workspace`、`10.3 常用标准库与高频 Crate`。
4. **T1–T2：`10.2 测试、检查与构建调优`**、重切 `3.1 结构体与枚举` + `3.2 模式匹配`、`附录 1 速查表`。

### 待沉淀到 `docs/cs/` 的剥离专题

- 《流融合（Stream Fusion）与零成本抽象的编译优化》：从 `8.2 闭包与迭代器` 剥离出来的急切求值 Cache 抖动、虚分发阻断内联、单态化、LLVM Inlining / SROA / BCE / SIMD 原理。

---

## 三、已确立的写作方法论与协作规范（务必遵守）

### 1. 核心写作方法论

- **叙述骨架为主、读者疑问为血肉（防两端极端）**：疑问是在推进讲述过程中自然冒出来的，既不直接丢知识点，也不写成纯 Q&A 碎片。
- **演进与痛点先行，禁止提前剧透**：开篇用简洁的演进过程/真实死结提问引出主题，**不要提前抛出后文陌生关键词造成理解负担**。
- **先讲必要性与真实场景，再讲规则与脱糖**：遇到编译期黑盒（闭包、状态机、`Future`）时，严格切分**业务代码 / 编译器展开伪代码（写完整）/ 运行时或硬件底层**三层。
- **对话期与落盘期分离**：复杂新章节先规划 → 对话期逐层打通 → 审核方案 → 统一落盘；落盘进 Rust 专书时**去掉 JS/TS/Python 大段代码类比**。
- **拒绝重复铺垫**：不先放简述表/汇总概念（如不硬造多余归纳术语）再逐条重复展开；一步到位。
- **反啰嗦，不反哲学**：保留每章开头的「核心结论 / 设计哲学」短评；生态与 API 章节附 docs.rs / 官方文档直达链接。

### 2. 配套 Labs 选品纪律

- **少而精，拒绝正文复读机**：只保留 ① 高危坑反例肉眼排雷（运行对比或取消注释触发编译报错/panic）；② 端到端综合实战 / 可复用工程脚手架。
- 已有 Lab 的重头戏（如 `lab2_typestate` 订单状态机），正文只讲核心思路与边界，不重复堆砌大段代码。

### 3. 书目边界清晰

- Rust 专书不强行对照 TS / Python / JS（跨语言横向对比归 `docs/pl/`）；
- 跨语言通用底层通识沉淀到 **`docs/cs/`** 并挂内链；
- 操作系统/硬件底层原理沉淀到 **`docs/linux/`** 并挂内链。

### 4. 排版避坑

- VitePress 侧边栏标题保持简短（4–9 字），避免换行；
- 正文中慎用列数多、单元格文本长的 Markdown 表格，优先紧凑要点列表。

### 5. 构建与推送工作流

- 每次更新文档后，在 `pl-lens/` 下运行 `pnpm run docs:build` 验证无死链（有 Lab 改动同时跑通对应 `cargo run --bin ...`），然后提交并 `git push origin master`；
- 提交时**严禁误提交** `labs/rust-basics/src/main.rs` 及未跟踪的 `Cargo.lock`。
