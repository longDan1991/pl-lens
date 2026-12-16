# PL Lens Rust 专书重构交接文档

> 交接时间：2026-12-16  
> 仓库路径：`pl-lens/`（远程 `origin/master`，GitHub Pages 自动部署：https://longdan1991.github.io/pl-lens/）

---

## 一、当前项目全景与已完成进度

本仓库为单仓多书知识库，当前已建 **7 个顶栏书目**：

| 书目 | 路径 | 当前进度 | 定位 |
|---|---|---|---|
| **PL 总书** | `docs/pl/` | `0.1`、`0.2`、`0.3 编译器与 LLVM` 已发布 | 跨语言横向对比与低延迟系统主线 |
| **Rust 专书** | `docs/rust/` | **已完成 19 / 28 篇**（模块 1–6、`7.1`、`附录 2`） | 基于官方 *The Rust Programming Language (2024 Edition)* 精炼重构 |
| **Linux 专书** | `docs/linux/` | `01 内存全链路`、`02 进程、线程与调度器`、`03 I/O 多路复用` 已发布 | 硬件与操作系统内核交界层 |
| **编程通识** | `docs/cs/` | `01 Unicode 与 UTF-8`、`02 哈希表与 HashDoS`、`03 事务与并发控制` 已发布 | 跨语言通用底层计算机科学通识 |
| **C++ / Go / Python 专书** | `docs/{cpp,go,python}/` | 仅概览占位 | 规划中 |

### Rust 专书已完成篇目（19 篇）

- **模块 1–2**：`1.1 工具链与 Cargo`、`2.1 变量与控制流`
- **模块 3**：`3.1 结构体与方法`、`3.2 枚举与匹配`、`3.3 集合与字符串`、`3.4 泛型与 Trait`、`3.5 类型转换`
- **模块 4**：`4.1 所有权与 Drop`、`4.2 借用与切片`、`4.3 智能指针`、`4.4 生命周期`
- **模块 5**：`5.1 线程模型与通道`、`5.2 共享状态与同步原语`、`5.3 并发常用第三方库`
- **模块 6**：`6.1 异步演进与无栈状态机`、`6.2 运行时、Waker 与 Pin`、`6.3 Tokio 用法与实战`
- **模块 7**：`7.1 错误处理与失败建模`
- **附录**：`附录 2 Rust 版本治理`

### 配套 Labs 清单（`pl-lens/labs/`）

- `labs/smart-pointers/`（4.3 配套）：`lab1_refcell`、`lab2_rc_refcell`、`lab3_weak`、`lab4_event_bus`
- `labs/concurrency/`（5.1–5.2 配套）：4 个多线程 / 通道 / 锁与死锁对比实验
- `labs/async-rust/`（6.3 配套，已精简为 3 个）：`lab1_tokio_pitfalls`（4 合 1 高危排雷）、`lab2_fanout_limit_timeout`（`JoinSet` + `Semaphore` + `timeout` 聚合模板）、`lab3_mini_tcp_chat`（端到端 TCP 广播服务器）
- `labs/error-handling/`（7.1 配套）：`lab1_api_error_codes`（内层 `anyhow` + Axum 边界层 `thiserror` `AppError` / `ErrorCode` / `IntoResponse` 脱敏映射实战）
- `labs/rust-basics/`：用户本地个人练习目录，**提交时严禁误提交 `labs/rust-basics/src/main.rs`**

---

## 二、剩余待编写篇目清单（共 9 篇，按 T0 → T1 → T2 推进顺序）

明线按「模块 7 高阶抽象与表达力 → 模块 8 Unsafe 与底层边界 → 模块 9 工程组织与工具箱 → 附录」组织；暗线按面试考察权重（T0/T1/T2）排写作优先级（正文不显式提面试）。侧边栏路径已在 `docs/.vitepress/config.mts` 全部预置：

| 序号 | 档位 | 篇目与目标路径 | 对应原书 | 重点内容与补强方向 |
|---|---|---|---|---|
| 1 | **T0** | **7.2 闭包与迭代器**<br>`docs/rust/07-abstractions/02-functional.md` | Ch 13.1/13.2/13.4, Ch 20.4 | 闭包匿名结构体脱糖、`Fn`/`FnMut`/`FnOnce` 与 `move`、函数指针 `fn` 与返回闭包、迭代器惰性求值与 `Iterator`/`IntoIterator` 零成本抽象 |
| 2 | **T0** | **7.3 动态分发与多态设计**<br>`docs/rust/07-abstractions/03-oop-dispatch.md` | Ch 18 | 去掉 OOP 外壳、补强设计哲学；`dyn Trait` 16B 胖指针与 `.rodata` vtable 布局、Dyn Compatibility（原 Object Safety）、单态化膨胀 vs 动态分发选型、Type-State 模式 |
| 3 | **T0** | **8.1 Unsafe、内存边界与 FFI**<br>`docs/rust/08-low-level/01-unsafe-ffi.md` | Ch 20.1 | **哲学：安全边界与 Soundness 契约**；5 种超能力、裸指针与别名规则（Stacked Borrows 直觉）、UB 红线、`MaybeUninit`/`PhantomData`、`#[repr(C)]` 与 `extern "C"`（配 Miri 抓 UB 小 Lab） |
| 4 | **T1** | **7.4 高级类型与元编程**<br>`docs/rust/07-abstractions/04-advanced-types-macros.md` | Ch 20.2, 20.3, 20.5 | 关联类型 vs 泛型（`Iterator` vs `From`）、默认泛型与运算符重载、UFCS、Supertrait、DST（`?Sized`）、ZST / Never `!`、`macro_rules!` 卫生性与三类过程宏原理 |
| 5 | **T1** | **8.2 标准库与编译器边界**<br>`docs/rust/08-low-level/02-std-and-compiler.md` | 扩展专题 | `core`/`alloc`/`std` 三层架构与 `no_std`、`#[lang]` 语言项编译器特权、`auto trait`、`prelude` 与纯库 Trait 边界 |
| 6 | **T1** | **9.1 模块、Crate 与 Workspace**<br>`docs/rust/09-engineering/01-modules-workspace.md` | Ch 7, 14.3 | 模块树、路径、文件映射与可见性（`pub(crate)`/`super`）、API re-export、Workspace 拆包与 **Feature Unification 坑** |
| 7 | **T1** | **9.3 常用标准库与高频 Crate**<br>`docs/rust/09-engineering/03-std-and-utils.md` | 工程工具箱 | 日常 7 类高频实用能力（最小可抄代码 + 避坑 + docs.rs 链接）：时间日期（`jiff`/`chrono`）、数学与随机数（`rand`/`rust_decimal`）、文件/路径/I/O、进程/环境/CLI（`clap`）、格式化与正则（`regex`）、序列化（`serde` 含 `&'de str`/`Cow` 零拷贝）、日志观测（`tracing` 含异步 Span 跨 `.await` 坑） |
| 8 | **T1–T2** | **9.2 测试、检查与构建调优**<br>`docs/rust/09-engineering/02-testing-and-build.md` | Ch 11, 14.1, App D | 单元 / 集成 / 文档测试边界与 `criterion`/`proptest` 入口、`Cargo.lock` Bin/Lib 策略、`rust-toolchain.toml`、Release Profiles（LTO/`codegen-units`）、`clippy`/`miri`/`cargo-expand` 实战 |
| 9 | **T2** | **附录 1 速查表**<br>`docs/rust/appendix/01-reference.md` | App A, B, C, Ch 19 | 关键字、运算符与符号、Derivable Traits、模式语法边角（守卫、`@`、`..`）一页速查；顺手将 Match Ergonomics、`ref`/move 绑定与可反驳性补入 `3.2 枚举与匹配` |

> 注：原书实战流水账章节（Ch 2 猜数字、Ch 5.2 长方形、Ch 12 `minigrep`、Ch 21 Web Server）已明确暂删；原 `7.3 模式语法` 取消独立成章，分别并入 `3.2` 与 `附录 1`。

---

## 三、已确立的写作方法论与协作规范（务必遵守）

### 1. 核心写作方法论（最重要）

- **叙述骨架为主、读者疑问为血肉（防两端极端）**：
  - 既不能“直接丢知识点”，也不能沦为纯 Q&A 碎片；**疑问需要地基，是在正常推进讲述的过程中自然冒出来的**。
  - 正确做法：先立一条从底向上或由浅入深的完整主线骨架，再把讨论中暴露出的真实疑惑、直觉误区与追问，作为主线推进中的自然关卡无缝嵌进去。
  - **跨书目一视同仁**：写 `docs/linux/`、`docs/cs/` 等关联专书时，同样必须贯彻这套方法论，不得敷衍省略。
- **先讲必要性与真实场景，再讲规则与脱糖**：
  - 对反直觉机制（如 `RefCell`、`Weak`、`Pin`、`Ordering`、异步通道），先抛出“不用它会怎么卡死/泄漏/崩溃”的真实工程现场，再展开机制。
  - 遇到编译期黑盒（闭包、状态机、`Future`）时，严格切分**业务代码 / 编译器展开伪代码（写完整而非残缺片段）/ 运行时或硬件底层**三层，避免搅混。
- **对话期与落盘期分离**：
  - 复杂新章节（如并发、异步、Unsafe）遵循**“先规划 → 对话期逐层打通底层原理与 API（可借用户熟悉的 JS/Python 类比建立心智映射）→ 审核重写方案 → 统一落盘”**。
  - 落盘进 Rust 专书时**去掉 JS/TS/Python 类比**，只保留纯粹的 Rust 视角与工程表达。
- **拒绝重复铺垫**：
  - 不在正文里先放一张简述对比表、下面又逐条重复展开；**直接一步到位对比详述**。
- **反啰嗦，不反哲学**：
  - 去掉零基础废话与手把手流水账，保留并强化每章开头的「核心结论 / 设计哲学」短评。
  - 兼顾深度学习与长期速查：生态与 API 章节列出核心用法与全貌，**无论列不列得完都附 docs.rs / 官方文档直达链接**。
  - 错误处理已在 `7.1` 集中打通（保留跨语言对照视角），后续章节可直接结合 `Result`/`?`/`thiserror`/`anyhow` 展开。

### 2. 配套 Labs 选品纪律

- **少而精，拒绝正文复读机**：正文伪代码或基础用法已经讲透的知识点，不再单建纯演示 API 的 Lab。
- 只保留正文替代不了的两类高价值实验：① **高危坑反例肉眼排雷**（能亲眼跑出数字对比或触发编译报错/panic）；② **端到端综合实战 / 可直接复用的工程脚手架**。

### 3. 书目边界清晰

- Rust 专书**不强行对照 TS / Python / JS**（跨语言横向对比归 `docs/pl/`）；
- 跨语言通用底层通识（编码、哈希表、事务与并发控制等）沉淀到 **`docs/cs/`** 并挂内链；
- 操作系统/硬件底层原理（内存、进程线程调度、I/O 多路复用等）沉淀到 **`docs/linux/`** 并挂内链。

### 4. 排版避坑

- VitePress 侧边栏标题保持简短（4–9 字），避免换行；
- 正文中**慎用列数多、单元格文本长的 Markdown 表格**（VitePress 窄屏下易单字换行），优先使用紧凑要点列表。

### 5. 构建与推送工作流

- 用户习惯**直接在 GitHub Pages 网站上阅读审阅**；每次更新完文档，在 `pl-lens/` 下运行 `pnpm run docs:build` 验证无死链（有 Lab 改动同时跑通对应 `cargo run --bin ...`）后，**直接提交并 `git push origin master`**；
- 提交时**严禁误提交**用户的本地练习文件 `labs/rust-basics/src/main.rs`。
