# 1.1 工具链与 Cargo

> **对应原书**：Ch 1（Getting Started）、Appendix E（Editions）、Appendix G（Nightly Rust）

**核心结论**：Rust 用「**发布列车（稳定性）** + **Edition（语法演进）**」两套正交机制，实现了在不分裂生态的前提下持续演进语言；日常开发一律以 `cargo` 为入口，`rustc` 只作为底层编译器存在。

---

## 一、设计哲学：Stability Without Stagnation

主流语言长期演进通常面临两难：要么像 C/C++ 一样背负历史包袱不敢改语法，要么像 Python 2→3 一样破坏兼容、撕裂生态。

Rust 的解法是把**编译器升级**与**破坏性语法变更**彻底解耦：

1. **向后兼容承诺**：升级 `stable` 编译器不应破坏已有的合法代码（除修复编译器 soundness 漏洞外）。
2. **每 6 周一班列车**：小步高频发布，消除“为了赶大版本截止日把半成品硬塞进去”的压力。
3. **Edition 隔离破坏性语法**：每约 3 年打包一次不兼容变更（如新增关键字、收紧临时值作用域），由项目在 `Cargo.toml` 显式选择开启；不同 Edition 的 crate 在编译期无缝混编链接。

---

## 二、工具链三件套：`rustup` / `rustc` / `cargo`

| 工具 | 职责 | 典型场景 |
|---|---|---|
| **`rustup`** | 工具链版本、发布通道与交叉编译目标管理器 | 升级编译器、切换 `stable`/`nightly`、装 `clippy`/`rustfmt`/目标三元组 |
| **`rustc`** | Rust 编译器本身 | 几乎不直接调用，由 `cargo` 驱动；仅在极简单文件实验或查特定编译参数时手敲 |
| **`cargo`** | 构建系统 + 包管理器 + 测试/文档运行器 | 新建工程、依赖解析、`check`/`build`/`run`/`test` |

### 工程中固定工具链的正确姿势

- 个人临时切换：`rustup override set nightly`（仅对当前目录生效，不入库）。
- 团队协作固定版本：在仓库根目录放 **`rust-toolchain.toml`**（纳入 Git），任何人进入目录执行 `cargo` 时 `rustup` 自动下载并切换到指定版本与组件：

```toml
[toolchain]
channel = "1.90.0" # 或 "stable" / "nightly-2026-08-01"
components = ["rustfmt", "clippy"]
```

> 离线文档随工具链一起安装：`rustup doc --std` 直开标准库文档，`rustup doc --book` 直开官方书。

---

## 三、发布列车与 Nightly 机制

### 1. 三条通道与 6 周列车

所有提交先合入主干 `main`，每晚自动构建 `nightly`；每 6 周从 `main` 切出 `beta`（只合回归修复，不进新特性）；再过 6 周，`beta` 转正为 `stable`，同时切出下一班 `beta`：

```text
nightly : * - * - * - * - * - * - * - * - * - * - * - *
                │                       │
beta    :       * - - (回归修复) - - *   * - - ...
                                    │
stable  :                           *  (仅维护最新一班，旧版立即 EOL)
```

### 2. Feature Gate：把实验特性关在笼子里

新特性通过 **RFC** 达成共识并实现后，会合入 `main` 并挂上 **feature gate**。

- 启用不稳定特性必须同时满足两个条件：**① 使用 `nightly` 工具链** + **② 在 crate 根显式声明 `#![feature(...)]`**。
- `beta` 与 `stable` 编译器在词法/语义检查阶段直接拒绝 `#![feature(...)]`，彻底杜绝库作者无意间让下游稳定版用户依赖不稳定 API。

---

## 四、Edition 机制与 Rust 2024

目前共有四个 Edition：`2015`、`2018`、`2021`、`2024`。`Cargo.toml` 缺省 `edition` 字段时默认按 `2015` 编译。

### 为什么跨 Edition 可以零成本互操作？

Edition 变更**只作用于编译前端**（词法解析、名称解析、局部语法糖与借用作用域规则），编译到中端 IR（HIR/MIR）后语义完全统一。因此：

- 你的项目用 `edition = "2024"`，依赖的第三方库停留在 `2015` / `2018` / `2021`，完全可以直接编译链接，无需等待上游升级。
- 绝大多数新特性（标准库 API、编译器优化、无冲突语法）会向所有 Edition 同步开放；只有涉及**新关键字**或**改变既有合法代码语义**的特性才会绑定到新 Edition。

### Rust 2024 Edition 核心变化速览

| 变更点 | 2024 之前 | Rust 2024 | 影响与迁移 |
|---|---|---|---|
| **新增保留字 `gen`** | 可作变量/函数名 | 保留给未来的生成器语法 | 旧标识符需改名或写原始标识符 `r#gen` |
| **`unsafe extern` 与属性** | `extern "C" {}` 和 `#[no_mangle]` 无需 `unsafe` | 强制写 `unsafe extern "C" {}`、`#[unsafe(no_mangle)]` | 把 FFI / 符号导出这类隐含安全前提显式标出 |
| **`if let` 临时值生命周期** | 临时值活到整个 `else` 块结束 | 临时值在进入 `else` 前即释放 | 减少 `if let` 与 `else` 之间的意外借用冲突 |
| **RPIT 生命周期捕获** | `impl Trait` 返回值默认不捕获部分生命周期 | 默认捕获所有在作用域内的类型与生命周期参数 | 需排除特定参数时用 `use<...>` 精确声明 |
| **Prelude 扩展** | 需手动 `use std::future::Future` | `Future`、`IntoFuture` 默认进入 prelude | 异步相关 trait 开箱即用 |

> 旧项目升级到新 Edition 前，先跑 `cargo fix --edition` 让编译器自动改写可机械迁移的语法，再改 `Cargo.toml` 里的 `edition = "2024"`。

---

## 五、Cargo 工程骨架与构建管线

### 1. 标准目录布局

```text
my_app/
├── Cargo.toml      # 包元数据、edition、依赖声明（手写维护）
├── Cargo.lock      # 精确依赖版本锁（Cargo 自动生成，勿手改）
├── src/
│   ├── main.rs     # 二进制 crate 入口
│   └── lib.rs      # 库 crate 入口（可与 main.rs 共存）
└── target/         # 构建产物（debug/ 与 release/，勿提交 Git）
```

**`Cargo.lock` 是否提交 Git？**
- **二进制应用（Binary）**：**必须提交**，保证 CI 与生产构建拿到完全一致的传递依赖版本。
- **纯库（Library）**：通常**不提交**（让下游应用决定最终解析版本；若需在 CI 测最低/最新依赖，另行配置）。

### 2. 构建命令与 Profile 差异

| 命令 | 产物路径 | 编译器做了什么 | 适用时机 |
|---|---|---|---|
| `cargo check` | 无二进制 | 词法/类型/借用检查，**跳过代码生成（LLVM）与链接** | 写代码期间高频验证，速度最快 |
| `cargo build` | `target/debug/` | 完整编译（`dev` profile：关闭优化 + 保留调试信息 + 开启整数溢出检查） | 本地调试、需要可执行文件 |
| `cargo run` | `target/debug/` | 增量 `build`（未改动则跳过编译）+ 运行 | 快速跑结果 |
| `cargo build --release` | `target/release/` | 开启优化（`opt-level = 3`）、关闭溢出检查，编译更慢但运行极快 | 发布部署、**一切性能测试/基准测试** |

> **性能测试铁律**：绝不在 debug 模式下做任何耗时评估——debug 与 release 的性能差距常达 10×–100×。

---

## 六、常用命令速查

| 需求 | 命令 |
|---|---|
| 新建二进制 / 库工程 | `cargo new app` / `cargo new --lib mylib` |
| 在已有目录初始化 Cargo | `cargo init` |
| 仅检查编译错误（最快） | `cargo check` |
| 发布模式编译并运行 | `cargo run --release` |
| 更新已安装的工具链 | `rustup update` |
| 查看已安装工具链与当前生效版本 | `rustup show` |
| 安装特定通道 / 自动迁移 Edition | `rustup toolchain install nightly` / `cargo fix --edition` |
