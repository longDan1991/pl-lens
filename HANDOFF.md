# PL Lens Rust 专书重构交接文档

> 交接时间：2026-12-04  
> 仓库路径：`pl-lens/`（远程 `origin/master`，GitHub Pages 自动部署：https://longdan1991.github.io/pl-lens/）

---

## 一、当前项目全景与已完成进度

本仓库为单仓多书知识库，当前已建 **7 个顶栏书目**：

| 书目 | 路径 | 当前进度 | 定位 |
|---|---|---|---|
| **PL 总书** | `docs/pl/` | `0.1`、`0.2`、`0.3 编译器与 LLVM` 已发布 | 跨语言横向对比与低延迟系统主线 |
| **Rust 专书** | `docs/rust/` | **已完成 15 / 27 篇**（模块 1–5、`附录 2`） | 基于官方 *The Rust Programming Language (2024 Edition)* 精炼重构 |
| **Linux 专书** | `docs/linux/` | `01 内存全链路`、`02 进程、线程与调度器` 已发布 | 硬件与操作系统内核交界层 |
| **编程通识** | `docs/cs/` | `01 Unicode 与 UTF-8`、`02 哈希表与 HashDoS`、`03 事务与并发控制` 已发布 | 跨语言通用底层计算机科学通识 |
| **C++ / Go / Python 专书** | `docs/{cpp,go,python}/` | 仅概览占位 | 规划中 |

### Rust 专书已完成篇目（11 篇）

- `1.1 工具链与 Cargo`（`docs/rust/01-toolchain/01-cargo-and-editions.md`）
- `2.1 变量与控制流`（`docs/rust/02-concepts/01-basics.md`）
- `3.1 结构体与方法`（`docs/rust/03-types-and-traits/01-structs.md`）
- `3.2 枚举与匹配`（`docs/rust/03-types-and-traits/02-enums.md`）
- `3.3 集合与字符串`（`docs/rust/03-types-and-traits/03-collections.md`）
- `3.4 泛型与 Trait`（`docs/rust/03-types-and-traits/04-generics-traits.md`）
- `3.5 类型转换`（`docs/rust/03-types-and-traits/05-type-conversions.md`）
- `4.1 所有权与 Drop`（`docs/rust/04-memory/01-ownership.md`）
- `4.2 借用与切片`（`docs/rust/04-memory/02-borrowing.md`）
- `4.3 智能指针`（`docs/rust/04-memory/03-smart-pointers.md`）
- `附录 2 Rust 版本治理`（`docs/rust/appendix/02-version-governance.md`）

---

## 二、剩余待编写篇目清单（共 13 篇，按推进顺序）

侧边栏路径已在 `docs/.vitepress/config.mts` 全部预置，按顺序新建文件并更新 `docs/rust/index.md`、`docs/index.md` 与侧边栏 `collapsed: false` 即可：

| 序号 | 篇目与目标路径 | 对应原书 | 重点内容与补强方向 |
|---|---|---|---|
| 1 | **4.4 生命周期**<br>`docs/rust/04-memory/04-lifetimes.md` | Ch 10.3 | 生命周期省略三条规则、结构体/方法标注、`T: 'static` vs `&'static T` 误区、**HRTB（`for<'a>`）** 与 **型变（Variance）** 实战判断 |
| 2 | **5.1 多线程并发**<br>`docs/rust/05-concurrency/01-threads.md` | Ch 16 | **哲学：并发是库不是语言特权**；`thread::spawn` vs `thread::scope`、`mpsc`、`Arc<Mutex<T>>` 与锁中毒、`Send`/`Sync` 自动推导与破坏条件 |
| 3 | **6.1 Future 与 Pin**<br>`docs/rust/06-async/01-future-pin.md` | Ch 17.1, 17.5 | **哲学：无栈协程与无内置运行时取舍**；去 `trpl` 封装；`async fn` 状态机脱糖、自引用与 `Pin<P>`/`Unpin`、`Poll`/`Waker` |
| 4 | **6.2 异步运行时**<br>`docs/rust/06-async/02-async-runtime.md` | Ch 17.2–17.4, 17.6 | `join!`/`select!`/`spawn` 语义差异、跨 `.await` 的 `Send` 约束、**Cancellation Safety**、`Stream` 与 `tokio` 调度 / `spawn_blocking` |
| 5 | **7.1 闭包与迭代器**<br>`docs/rust/07-paradigms-and-low-level/01-functional.md` | Ch 13.1/13.2/13.4, Ch 20.4 | 闭包匿名结构体脱糖、`Fn`/`FnMut`/`FnOnce` 与 `move`、函数指针 `fn` 与返回闭包、迭代器惰性求值与 `Iterator`/`IntoIterator` 零成本抽象 |
| 6 | **7.2 OOP 与动态分发**<br>`docs/rust/07-paradigms-and-low-level/02-oop-dispatch.md` | Ch 18 | **重点加强 18.1 OOP 设计哲学拆解**；`dyn Trait` 16B 胖指针与 `.rodata` vtable 布局、Dyn Compatibility（原 Object Safety）、静态 vs 动态分发选型、Type-State 对比 OOP 状态模式 |
| 7 | **7.3 模式语法**<br>`docs/rust/07-paradigms-and-low-level/03-patterns.md` | Ch 19 | 所有可用位置、可反驳性（Refutability）、完整解构语法（守卫、范围、`@` 绑定、`ref`、`..`）收束速查 |
| 8 | **7.4 Unsafe 与 FFI**<br>`docs/rust/07-paradigms-and-low-level/04-unsafe-ffi.md` | Ch 20.1 | **哲学：安全边界与 Soundness 契约**；5 种超能力、裸指针与别名规则（Stacked Borrows 直觉）、UB 红线、`MaybeUninit`/`PhantomData`、`#[repr(C)]` 与 `extern "C"` |
| 9 | **7.5 高级类型与宏**<br>`docs/rust/07-paradigms-and-low-level/05-advanced-types-macros.md` | Ch 20.2, 20.3, 20.5 | 关联类型 vs 泛型、默认泛型与运算符重载、UFCS、Supertrait、DST（`?Sized`）、Never `!`、`macro_rules!` 卫生性与三类过程宏原理（若篇幅偏重可就地拆成 `7.5` + `7.6`） |
| 9.5 | **7.6 标准库与编译器边界**<br>`docs/rust/07-paradigms-and-low-level/06-std-and-compiler.md` | 扩展专题 | `core`/`alloc`/`std` 三层架构与 `no_std`、`#[lang]` 语言项编译器特权、`auto trait`、`prelude` 与纯库 Trait 边界 |
| 10 | **8.1 错误处理**<br>`docs/rust/08-engineering/01-error-handling.md` | Ch 9 | **哲学：错误即值 vs 异常机制**；`panic!`（unwind vs abort）、`Result`/`Option` 组合子、`?` 与 `From` 脱糖、库用 `thiserror` / 应用用 `anyhow` 分层约定 |
| 11 | **8.2 自动化测试**<br>`docs/rust/08-engineering/02-testing.md` | Ch 11 | 单元 / 集成 / 文档测试边界与常用属性，跳过基础科普 |
| 12 | **8.3 模块与 Crate**<br>`docs/rust/08-engineering/03-modules.md` | Ch 7 | 去掉餐厅长示例，直给模块树、路径、文件映射与可见性（`pub(crate)`/`super`） |
| 13 | **8.4 Cargo 进阶**<br>`docs/rust/08-engineering/04-cargo-tools.md` | Ch 14.1, 14.3, App D | 承接从 1.1 剥离的工程配置：`Cargo.lock` Bin/Lib 策略、`rust-toolchain.toml`、Release Profiles（LTO/`codegen-units`）、Workspaces、`clippy`/`miri`/`cargo-expand` 实战 |
| 14 | **附录 1 速查表**<br>`docs/rust/appendix/01-reference.md` | App A, B, C | 关键字、运算符与符号、Derivable Traits 一页速查 |

> 注：原书实战流水账章节（Ch 2 猜数字、Ch 5.2 长方形、Ch 12 `minigrep`、Ch 21 Web Server）已明确暂删，待正文推进完成后再决定 `labs/` 配套实战项目。

---

## 三、已确立的编写与协作规范（务必遵守）

1. **书目边界清晰**：
   - Rust 专书**不强行对照 TS / Python**（跨语言横向对比归 `docs/pl/`）；
   - 遇到跨语言通用底层通识（如编码、数据结构、网络协议）沉淀到 **`docs/cs/`** 并挂外链；
   - 遇到操作系统/硬件底层原理沉淀到 **`docs/linux/`** 并挂外链。
2. **写作风格**：
   - **反啰嗦，不反哲学**：去掉零基础废话与手把手流水账，保留并强化每章开头的「设计哲学 / 宏观认知」短评；
   - **兼顾深度学习与长期速查**：结构遵循「设计哲学 → 核心心智模型/内存或编译脱糖 → 规则边界与反例 → 实战高频 API / 第三方 Crate（如适用） → 高频编译报错速查」；
   - **错误处理保持独立**：前 7 个模块不展开 `Result`/`?` 机制，统一留到 `8.1` 集中讲。
3. **排版避坑**：
   - VitePress 侧边栏标题保持简短（4–9 字），避免换行；
   - 正文中**慎用列数多、单元格文本长的 Markdown 表格**（在 VitePress 窄屏下会单字换行很难看），优先使用紧凑的要点列表。
4. **构建与推送工作流**：
   - 用户习惯**直接在 GitHub Pages 网站上阅读审阅**；每次更新完文档，在 `pl-lens/` 下运行 `pnpm run docs:build` 验证无死链后，**直接提交并 `git push origin master`**；
   - 注意仓库工作区中用户本地可能有自行练习修改的 `labs/rust-basics/src/main.rs`，提交文档时**不要误提交**用户的本地练习文件。
