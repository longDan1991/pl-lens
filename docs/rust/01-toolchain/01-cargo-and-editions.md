# 1.1 工具链与 Cargo

> **对应原书**：Ch 1（Getting Started）

**核心结论**：装好 `rustup` 就一次性拥有了 Rust 工具链三件套（`rustup` / `rustc` / `cargo`）。日常开发一律以 `cargo` 作为项目入口，`rustc` 只在极简单文件实验时直接调用。

> 关于 Rust 自身的发布列车、Nightly 与 Edition 演进机制，见 [附录 2 Rust 版本治理](/rust/appendix/02-version-governance)；关于工程发布、`Cargo.lock` 策略与 Release Profile 调优，见 `8.4 Cargo 进阶`。

---

## 一、安装与环境验证

官方统一入口：[https://rustup.rs](https://rustup.rs/)（也见 [官方安装指南](https://doc.rust-lang.org/book/ch01-01-installation.html)）。

- **macOS / Linux**：

```bash
curl --proto '=https' --tlsv1.2 https://sh.rustup.rs -sSf | sh
```

- **Windows**：从 [rustup.rs](https://rustup.rs/) 下载运行 `rustup-init.exe`（需安装 Visual Studio C++ Build Tools 提供链接器）。

安装完成后重开终端，验证三个核心命令可用：

```bash
rustup --version
rustc --version
cargo --version
```

> **本地离线文档**：`rustup` 安装时已把完整文档下到本地，断网也能查：
> - `rustup doc --std`：打开标准库 API 文档
> - `rustup doc --book`：打开官方教程

---

## 二、工具链三件套

| 工具 | 定位 | 干什么用 |
|---|---|---|
| **`rustup`** | 工具链管理器 | 安装、更新、卸载与切换编译器版本和组件（如 `rustfmt`、`clippy`） |
| **`rustc`** | Rust 编译器 | 将 `.rs` 源码编译为本地机器码可执行文件或库；日常由 `cargo` 在后台调用 |
| **`cargo`** | 构建系统 + 包管理器 | 创建工程、拉取与解析依赖、统一驱动 `check` / `build` / `run` / `test` |

---

## 三、Hello, World!（直接用 `rustc`）

新建目录并写入 `main.rs`：

```rust
fn main() {
    println!("Hello, world!");
}
```

编译并运行：

```bash
rustc main.rs
./main          # Windows: .\main.exe
```

三个最小语法锚点：
1. **`fn main()`**：程序固定入口，无参数、无返回值。
2. **`println!`**：末尾带 `!` 表示这是一个**宏（Macro）**而非普通函数；宏在编译期展开代码，因此能做编译期格式串检查。
3. **AOT 编译**：`rustc` 直接产出独立原生二进制文件，运行期不依赖虚拟机或外部运行时，把二进制拷贝到同平台机器即可直接跑。

---

## 四、Hello, Cargo!（标准工程起步）

真实项目不会手敲 `rustc`，而是用 `cargo` 统一管理源码、依赖和构建产物。

### 1. 创建项目

```bash
cargo new hello_cargo
cd hello_cargo
```

生成的标准骨架：

```text
hello_cargo/
├── Cargo.toml      # 项目配置清单（包名、版本、edition、依赖列表）
├── src/
│   └── main.rs     # 源码统一放在 src/ 下
└── .gitignore      # 默认忽略 target/（若已在 Git 仓库内则不重复初始化）
```

`Cargo.toml` 初始内容（TOML 格式）：

```toml
[package]
name = "hello_cargo"
version = "0.1.0"
edition = "2024"

[dependencies]
```

> 已有目录想接入 Cargo，直接在目录内执行 `cargo init` 即可，不必新建子目录。

### 2. 检查、构建与运行

| 命令 | 行为 | 产物路径 | 什么时候用 |
|---|---|---|---| 
| **`cargo check`** | 只做语法、类型与借用检查，**不生成可执行文件** | 无 | 写代码期间高频自检，速度远快于 `build` |
| **`cargo build`** | 完整编译（默认 debug 模式，未优化、带调试符号） | `target/debug/<name>` | 需要产出可执行文件做调试 |
| **`cargo run`** | 若源码有改动则先增量编译，再直接运行 | `target/debug/<name>` | 日常开发最快跑出结果 |
| **`cargo build --release`** | 开启编译器优化进行编译（编译较慢，运行快） | `target/release/<name>` | 正式发布或测真实运行性能 |

首次构建会在根目录自动生成 `Cargo.lock`（记录依赖的精确解析版本，由 Cargo 自动维护，无需手改）。

---

## 五、起步命令速查

| 需求 | 命令 |
|---|---|
| 新建可执行项目 / 库项目 | `cargo new app` / `cargo new --lib mylib` |
| 在当前目录初始化 Cargo 工程 | `cargo init` |
| 最快检查能否通过编译 | `cargo check` |
| 编译并运行（开发 / 优化模式） | `cargo run` / `cargo run --release` |
| 更新本机 Rust 工具链 | `rustup update` |
| 查看当前激活的工具链与版本 | `rustup show` |
