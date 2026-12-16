# 7.1 错误处理与失败建模：为什么 Rust 拒绝异常，却也没有沦为满屏 `if err != nil`？

> **核心结论**：错误处理设计的本质是**显式性**（签名能否一眼看出会失败）、**强制性**（编译器能否阻止静默忽略）与**传播成本**（多层透传的样板量与运行时开销）的三角权衡。Rust 把「不可恢复的程序 Bug」交给 `panic!`，把「可恢复的预期失败」编码为普通和类型 `Result<T, E>`，再用 `?` + `From` 提供显式、零展开开销的语言级传播，最后将错误建模分层交由 `thiserror`（库）与 `anyhow`（应用）收口。

---

## 一、为什么需要重新设计错误处理？跨语言演进与死结

在看 Rust 语法之前，先看清楚过去四条主流路线各自撞上的墙：

- **哨兵值 + 全局状态（C：`-1`/`NULL` + `errno`）**
  - **优点**：零运行时开销。
  - **死结**：返回值与正常值域冲突；调用方不检查也不会报错，极易静默吞错；全局/线程局部 `errno` 随时可能被后续调用覆盖。
- **非受检异常（Unchecked Exception：Python / JS / C++）**
  - **含义**：编译器不要求在函数签名里声明可能抛出的异常，运行时沿调用栈隐式向上冒泡。
  - **死结**：读 `a(); b();` 时肉眼看不出哪一行会突然跳走（**隐形控制流**），中途跳出极易留下改了一半的共享状态；且在 C++ 等无 GC 语言里，即便正常路径采用零成本模型，可执行文件仍要背负庞大的展开表，一旦真的 `throw`，查表展开比普通 `return` 慢几十到几百倍，高频失败路径根本不敢用异常。
- **受检异常（Checked Exception：Java `throws`）**
  - **含义**：编译器强制把异常写进函数签名，调用方必须 `try/catch` 或继续 `throws`，否则直接编译失败。
  - **死结**：异常不是普通值，游离在类型系统的组合能力之外。一旦进入泛型或高阶函数（如 `Stream.map`），标准接口 `Function<T, R>` 的 `apply` 没有声明 `throws`，受检异常直接卡死编译：

```java
String readFile(Path p) throws IOException {
    return Files.readString(p);
}

// ❌ 编译错误：Function.apply 未声明 throws IOException
List<String> contents = paths.stream()
    .map(p -> readFile(p))
    .toList();

// 工程中被迫包成 RuntimeException，受检的初心彻底破产
List<String> contents = paths.stream()
    .map(p -> {
        try {
            return readFile(p);
        } catch (IOException e) {
            throw new UncheckedIOException(e);
        }
    })
    .toList();
```

- **多返回值（Go：`(T, error)`）**
  - **优点**：错误降格为普通值，控制流显式、无栈展开开销。
  - **死结**：`(T, error)` 是**积类型（Product Type）**，`T` 与 `error` 同时存在，类型系统无法阻止调用方跳过 `if err != nil` 直接使用占位零值 `T`；同时缺少语言级传播语法，每一层调用都要手写 3 行样板代码：

```go
func readAndDouble(path string) (int, error) {
    data, err := os.ReadFile(path)
    if err != nil {
        return 0, err // 失败时仍被迫返回一个占位 0
    }
    n, err := strconv.Atoi(strings.TrimSpace(string(data)))
    if err != nil {
        return 0, err
    }
    return n * 2, nil
}
```

### Rust 的收口方式与客观代价

Rust 把上面四条路线的优点拼在一起，用类型系统补齐各自的洞：

1. **和类型（Sum Type）替代二元组**：`enum Result<T, E> { Ok(T), Err(E) }` 在类型层面严格互斥——不解包就**物理上拿不到 `T`**；配合 `#[must_use]`，即使返回 `Result<(), E>`，直接丢弃也会触发编译告警。
2. **显式语言级传播（`?` + `From`）**：把 `match` 与错误类型转换压成一个 `?`，传播手感接近异常，但每个提前退出点都明明白白写在行尾；同时 `Result` 是普通值，天然兼容泛型、闭包、迭代器与 `Future`：

```rust
// 闭包直接返回 Result，collect 在第一个 Err 处自动短路，无需任何包装妥协
let contents: Result<Vec<String>, std::io::Error> = paths
    .iter()
    .map(|p| std::fs::read_to_string(p))
    .collect();
```

3. **两类失败硬切分**：可恢复失败走 `Result`（普通函数返回，无展开表开销）；不可恢复的程序 Bug 走 `panic!`。
4. **客观代价**：类型设计成本前移给了开发者——函数里混用多种第三方库错误时，不能像 Python/JS 那样直接不管，必须显式统一错误类型；此外 `Result<T, E>` 的栈尺寸由较大分支决定，需要留意体积膨胀问题（见文末）。

---

## 二、不可恢复错误：`panic!` 与运行时行为

### 1. “可恢复”与“不可恢复”到底在恢复什么？

- **可恢复（`Result`）**：恢复的是**调用方的正常业务流程**。配置文件缺失、网络超时、用户输入非法格式都在预期之内，程序内部数据结构完好，调用方明确知道如何兜底（重试、用默认值、返回 400）。
- **不可恢复（`panic!`）**：不是物理上救不回来，而是**程序自身的逻辑契约/不变量已经被打破**（即写出了 Bug），例如数组越界、除零、`assert!` 失败、状态机落入不可能分支。此时继续运行反而可能拿着脏状态破坏外部数据。

### 2. 基础用法与工程边界

- `panic!("msg")`：主动触发崩溃。
- `unwrap()` / `expect("不变量说明")`：强行取出 `Option`/`Result` 的内部值，失败则 panic。**工程中几乎永远用 `expect` 替代 `unwrap`**——`expect` 的文案不是给用户看的报错提示，而是**你的不变量证明**（例如 `.expect("静态正则字面量已校验合法")`），一旦触发能立刻定位哪条假设破产。
- `todo!()` / `unimplemented!()` / `unreachable!()`：分别用于未完成占位、刻意不实现、以及标记逻辑上不可能到达的分支。

### 3. 底层机制：为什么不能“当作执行完了，正常 `Drop`”？

一个常见直觉疑问是：既然 Rust 有 RAII，出错时直接跳到函数末尾把局部变量全 `Drop` 掉不行吗？看下面这段代码就知道为什么不行：

```rust
fn f2() {
    let a = std::fs::File::open("a.txt").unwrap(); // ① a 已初始化
    f3();                                          // ② 假设 f3() 内部 panic!
    let b = std::fs::File::open("b.txt").unwrap(); // ③ 尚未执行，b 是未初始化内存
} // 正常结束时生成 drop(b); drop(a);
```

- **半路崩掉时，存活变量集合不同**：第 ② 步崩了绝不能去 `drop(b)`，否则会析构未初始化内存。
- **为什么普通 `return` 不需要特殊机制**：`return` 是静态写死的退出点，编译器直接在 `ret` 指令前插入 `drop(a)` 即可。
- **为什么跨函数 `panic!` 需要展开表（Unwind Table）**：`f2()` 调用 `f3()` 时没有手写 `if f3_panicked`。为了不给 99.99% 不出错的正常路径插入分支检查，现代编译器把「停在哪条指令地址时该 `Drop` 哪些变量、如何恢复上一帧栈指针」抽出来，单独存进可执行文件的只读静态查找表（Linux ELF 中常见 `.eh_frame` / `.gcc_except_table`）。正常执行完全不碰这张表；一旦触发 `panic!`，运行时才拿当前 PC 地址逐帧查表、跳去清理代码（Landing Pad）执行 `Drop`。

基于这套机制，Rust 提供两种 `panic!` 运行时策略：

- **`unwind`（默认）**：查展开表逐层调 `Drop` 释放资源（关文件、释放锁），最后终止**当前线程**（默认不会杀掉整个进程）。
  - 副作用：若线程持有 `Mutex` 锁时发生 panic，unwind 会释放锁并将该锁标记为**中毒（`PoisonError`）**（详见 [5.2 共享状态与同步原语](/rust/05-concurrency/02-sync-primitives)），提醒后续线程共享数据可能已撕裂。
- **`abort`**：不查展开表、不调任何 `Drop`，直接由 OS 立即终止进程并一次性回收全部内存与句柄。在 `Cargo.toml` 中配置：

```toml
[profile.release]
panic = "abort"
```

配为 `abort` 后，编译器不再生成展开表与 Landing Pad，二进制体积会明显缩小，适合 CLI、嵌入式或由容器编排自动重启的无状态服务。

### 4. 为什么 `catch_unwind` 不能当 `try/catch` 用？

`std::panic::catch_unwind(|| { ... })` 可以拦截当前线程的 panic，但官方文档明确反对拿它做常规错误处理：

1. 一旦目标项目配置了 `panic = "abort"`，`catch_unwind` **直接失效**，进程照样当场终止。
2. 它的真实职责只有两个：**FFI 边界**（Rust panic 跨过 C ABI 边界属于未定义行为，必须拦住转成错误码）和 **线程池 / Web 框架顶层隔离**（单个请求线程崩溃不连累其他请求）。

---

## 三、`Result<T, E>` 与 `Option<T>` 基础用法全貌

`Result<T, E>` 与 `Option<T>` 的枚举基础与穷尽匹配已在 [3.2 枚举与匹配](/rust/03-types-and-traits/02-enums) 介绍，本节聚焦日常处理与链式组合子。

### 1. 基础分支与早返回：`let ... else`

只靠 `match` 嵌套三层就会产生严重右缩进。Rust 1.65+ 的 `let ... else` 专门用于「失败就早返回、成功值留在当前作用域继续用」：

```rust
fn parse_first_line(path: &str) -> u16 {
    let Ok(text) = std::fs::read_to_string(path) else {
        return 8080; // else 分支必须发散（return / break / continue / panic!）
    };
    text.trim().parse().unwrap_or(8080)
}
```

### 2. 高频组合子（按意图分组）

组合子在编译期会被内联展开，运行时与手写 `match` 零差异：

- **取值与兜底**
  - `unwrap_or(default)`：直接传默认值（适合字面量与廉价 `Copy` 类型）。
  - `unwrap_or_else(|| compute())`：传闭包，仅在 `Err`/`None` 时惰性求值。
  - `unwrap_or_default()`：失败时返回 `T::default()`。
  - **性能坑**：`opt.unwrap_or(String::from("fallback"))` 即便 `opt` 为 `Some`，也会先在堆上分配 `String` 再丢弃；只要默认值存在构造开销，必须改用 `unwrap_or_else`。
- **链式变换**
  - `map(|v| ...)`：仅变换 `Ok`/`Some` 内的成功值，错误原样透传。
  - `map_err(|e| ...)`：仅变换 `Err` 内的错误值，临时转换错误类型而不必实现 `From`。
  - `and_then(|v| ...)`：成功时继续执行**另一个也可能失败的操作**，避免嵌套出 `Result<Result<T, E>, E>`。
  - `or_else(|e| ...)`：失败时尝试兜底恢复（如读缓存失败转查数据库）。
- **`Option` 与 `Result` 互转**
  - `opt.ok_or(err)` / `opt.ok_or_else(|| ...)`：`Option<T>` → `Result<T, E>`（同样注意后者惰性求值）。
  - `res.ok()` / `res.err()`：`Result<T, E>` → `Option<T>` / `Option<E>`。
  - `transpose()`：`Option<Result<T, E>>` ↔ `Result<Option<T>, E>`（写解析器、配置可选字段校验时极高频）。
- **避开所有权移走**
  - `as_ref()` / `as_mut()`：将 `&Result<T, E>` 转为 `Result<&T, &E>`，防止 `map` 消费原变量所有权。
  - `as_deref()`：在 `as_ref()` 基础上再做一次 `Deref`（如 `Option<String>` → `Option<&str>`）。

```rust
let port: u16 = std::env::var("PORT")
    .ok()                                // Result -> Option（忽略 VarError）
    .and_then(|s| s.parse::<u16>().ok()) // 链式解析并拍平嵌套
    .unwrap_or(8080);

let name: Option<String> = Some("rust".into());
let len = name.as_deref().map(|s| s.len()); // 借用为 Option<&str>，不移走 name
println!("{name:?}, {len:?}");
```

---

## 四、错误传播：`?` 运算符与 `From` 脱糖

业务函数里绝大多数错误当前层处理不了，只能往上层传播。Rust 用 `?` 运算符提供显式语言级传播。

### 1. 三层拆解：业务代码 → 编译器展开 → 底层机制

假设函数同时读文件（`io::Error`）并解析端口（`ParseIntError`），对外统一返回 `AppError`：

```rust
use std::{fs, io, num::ParseIntError};

enum AppError {
    Io(io::Error),
    Parse(ParseIntError),
}

impl From<io::Error> for AppError {
    fn from(e: io::Error) -> Self { AppError::Io(e) }
}

impl From<ParseIntError> for AppError {
    fn from(e: ParseIntError) -> Self { AppError::Parse(e) }
}

// ① 业务代码
fn read_port(path: &str) -> Result<u16, AppError> {
    let text = fs::read_to_string(path)?;   // 产生 io::Error
    let port = text.trim().parse::<u16>()?; // 产生 ParseIntError
    Ok(port)
}
```

**② 编译器展开后的等价伪代码**（`?` 的自动转换没有任何黑魔法，就是调用 [3.5 类型转换](/rust/03-types-and-traits/05-type-conversions) 中的 `From::from`）：

```rust
fn read_port(path: &str) -> Result<u16, AppError> {
    let text = match fs::read_to_string(path) {
        Ok(val) => val,
        Err(err) => return Err(From::from(err)), // 查 AppError: From<io::Error>
    };
    let port = match text.trim().parse::<u16>() {
        Ok(val) => val,
        Err(err) => return Err(From::from(err)), // 查 AppError: From<ParseIntError>
    };
    Ok(port)
}
```

**③ 底层机制（`Try` trait）与 4 个关键推论**：

1. **自动转换的条件**：`Err(err)` 能通过 `?` 转成函数返回错误类型 `E`，当且仅当存在 `impl From<SourceErr> for E`；否则直接编译报错。
2. **同类错误无需手写 `From`**：标准库内置毯子实现 `impl<T> From<T> for T`，同类错误零开销原样透传。
3. **`fn main()` 也能用 `?`**：`main` 支持返回 `Result<(), E>`（其中 `E: Debug`），且标准库实现了 `impl<E: Error> From<E> for Box<dyn Error>`，所以原型代码常见 `fn main() -> Result<(), Box<dyn std::error::Error>>`。
4. **`?` 同时支持 `Option`，但不能与 `Result` 直接混用**：`?` 底层由标准库（目前仍为 nightly 的）`Try` trait 驱动。在返回 `Option<T>` 的函数中 `opt?` 遇到 `None` 会提前返回 `None`；但 `None` 不携带错误值，无法经由 `From` 变成 `Result<_, E>`，混用时必须显式桥接（`.ok_or_else(|| ...)?` 或 `.ok()?`）。

---

## 五、跨层错误聚合：`std::error::Error` 与类型擦除

上面手写 `AppError` 立刻暴露出两个工程痛点：**每个子错误都要手写 `From` 样板太重**；且多层透传到顶层时，若只剩一句 `"No such file or directory"`，**业务上下文全丢了**（根本不知道是读配置挂了还是读证书挂了）。

其他语言同样面对这个问题，只是靠不同机制解决：

- **Python / JS / Java**：靠继承体系（所有异常继承自 `Exception`/`Error`）天然统一类型，靠包装链补上下文（Python `raise ... from e`、JS `new Error(msg, { cause: e })`）；代价是失去编译期穷举能力。
- **Go**：所有错误实现同一个 `error` 接口，靠 `fmt.Errorf("read config %s: %w", path, err)` 逐层包装上下文，调用方用 `errors.Is`/`errors.As` 在运行时沿链条向下查；同样无法在编译期穷举错误变体。

Rust 默认无继承、默认静态类型，先把标准底座定在 `std::error::Error`，再把**库**与**应用**两条路拆开。

### 1. `std::error::Error` 的最小契约

```rust
pub trait Error: std::fmt::Debug + std::fmt::Display {
    // 返回触发当前错误的底层根因，串联起完整错误链
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        None
    }
}
```

- **`Display` + `Debug` 作为 supertrait**：`Display` 输出面向用户/日志的可读文案，`Debug` 输出结构化调试信息。
- **`source(&self)` 串联错误链**：对应 Python 的 `__cause__`、JS 的 `cause`、Go 的 `Unwrap()`，日志框架可沿 `source()` 一路打印到根因。

手写一个完整自定义错误需要同时实现 `Display`、`Error::source` 和各个 `From`：

```rust
use std::{fmt, io};

#[derive(Debug)]
pub enum ConfigError {
    Io(io::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConfigError::Io(_) => write!(f, "failed to read config"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            ConfigError::Io(e) => Some(e),
        }
    }
}

impl From<io::Error> for ConfigError {
    fn from(e: io::Error) -> Self { ConfigError::Io(e) }
}
```

### 2. `Box<dyn Error>` 在实战中的坑

教程里常用 `Result<T, Box<dyn std::error::Error>>` 做类型擦除，但一进入多线程或 [6.3 Tokio 用法与实战](/rust/06-async/03-tokio-runtime) 中的 `tokio::spawn` 就会直接编译失败：

- `Box<dyn Error>` 默认**不满足 `Send + Sync`**，无法跨线程或跨 `.await` 传递。
- 即使补全成 `Box<dyn std::error::Error + Send + Sync + 'static>`，它依然缺少**附加上下文（`.context(...)`）**和**调用栈（Backtrace）**能力，因此生产代码中基本被 `anyhow::Error` 取代。

---

## 六、工程分层：`thiserror`（库）vs `anyhow`（应用）

Rust 社区已形成高度一致的分层共识，因为库代码与应用代码对错误的诉求恰好相反：

- **库（Library）用 `thiserror`**：调用方可能需要对不同失败做精确 `match` 恢复（例如 `NotFound` 则新建、`Timeout` 则重试）。保留强类型枚举，用过程宏在编译期自动生成 `Display`/`Error::source`/`From`，**零运行时开销且不向调用方泄漏任何 `thiserror` 依赖**。
- **应用（Application / CLI / 服务内部）用 `anyhow`**：顶层通常只需要记录完整上下文链并上报/退出，不需要穷举底层 20 种错误。用类型擦除容器一键 `?` 吸收所有实现了 `std::error::Error` 的错误，重点在于沿途挂业务上下文。

### 1. `thiserror` 基础用法

```rust
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConfigError {
    // #[from] 同时生成 From<io::Error> 与 Error::source()
    #[error("failed to read config file")]
    Io(#[from] std::io::Error),

    // 带字段格式化；当多个变体包裹同一种底层错误时，用 #[source] + 调用点 map_err 区分
    #[error("invalid port `{raw}`")]
    InvalidPort {
        raw: String,
        #[source]
        source: std::num::ParseIntError,
    },

    // 原样透传底层错误的 Display 与 source
    #[error(transparent)]
    Other(#[from] SubCrateError),
}
```

> **注意**：如果同一枚举下有两个变体都包含 `std::io::Error`（例如“读配置失败”和“写日志失败”），不能同时标注 `#[from]`，否则 `From<io::Error>` 实现冲突；应改用 `#[source]` 并在调用点用 `.map_err(...)` 显式区分语义。

### 2. `anyhow` 基础用法

```rust
use anyhow::{anyhow, bail, ensure, Context, Result};

fn load_port(path: &str) -> Result<u16> {
    // 附带动态上下文：必须用 with_context 惰性拼接，避免成功路径做无谓堆分配
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("failed to read config at `{path}`"))?;

    // 静态字符串上下文可以直接用 context
    let port: u16 = text
        .trim()
        .parse()
        .context("port must be a valid u16")?;

    // 快捷断言与提前返回宏
    ensure!(port >= 1024, "privileged port {port} is not allowed");
    if port == 9999 {
        bail!("port 9999 is reserved"); // 等价于 return Err(anyhow!(...))
    }

    Ok(port)
}
```

实用细节：

- **三种格式化输出**：
  - `{e}`（`Display`）：仅打印最外层上下文一句话。
  - `{e:#}`：单行串联完整错误链（`outer: middle: root cause`）。
  - `{e:?}`（`Debug`）：多行 `Caused by:` 完整链条；设置环境变量 `RUST_BACKTRACE=1` 时自动附带调用栈。
- **按需类型还原**：`if let Some(io_err) = err.downcast_ref::<std::io::Error>() { ... }`（等价于 Go 的 `errors.As`）。
- **内存布局优化**：`anyhow::Error` 将 vtable 挪进了堆分配对象头部，栈上仅占 **8 字节瘦指针**（比 `Box<dyn Error>` 的 16 字节胖指针更小），且内置 `Send + Sync + 'static`。

### 3. 边界衔接与 Web/RPC 例外

- **标准衔接**：底层库暴露 `thiserror` 强类型枚举 → 应用层直接 `?` 吸收进 `anyhow::Result` 并 `.with_context(...)` 补充现场信息。
- **重要例外（API 边界层）**：在 Web/gRPC 服务的最外层接口（如 Axum `Handler`），不同业务失败需要映射为明确的状态码（400 / 401 / 404 / 500）且不能把内部数据库报错直接暴露给客户端。**这一层反而通常定义 `thiserror` 枚举并实现 `IntoResponse`**，把可预期业务错误与内部 `#[from] anyhow::Error`（统一映射为 500 并打日志）清晰隔开。

---

## 七、高频反模式与性能边界

- **`Result<T, E>` 体积膨胀（`clippy::result_large_err`）**
  - `enum Result<T, E>` 的栈大小等于 `tag + max(size_of::<T>(), size_of::<E>())`。
  - 若 `T` 只有 8 字节（如 `u64`），而错误枚举 `E` 直接内嵌了大结构体（如 256 字节），即便 99.99% 的调用都走 `Ok` 路径，每次返回也都要在栈上拷贝 264 字节。
  - **优化**：将大错误装进 `Box`（`Result<T, Box<BigError>>` 或枚举内包裹 `Box<LargePayload>`），把 `Err` 分支压回 8 字节指针大小。
- **用 `map_err(|e| format!("{e}"))` 写死字符串**：直接销毁原始错误类型与 `source()` 链条，上层无法 `downcast` 也无法追溯根因。
- **公共库 API 返回 `String` 或 `()` 当错误**：迫使调用方靠脆弱的字符串匹配判断失败原因。
- **热路径误用立即求值 API**：在成功路径上反复触发 `unwrap_or(alloc())`、`ok_or(alloc())` 或 `.context(format!(...))` 的无谓堆分配，统一改为 `*_else` / `with_context`。

---

## 官方文档与参考链接

- [`std::result` 模块文档](https://doc.rust-lang.org/std/result/)
- [`std::option` 模块文档](https://doc.rust-lang.org/std/option/)
- [`std::error::Error` Trait](https://doc.rust-lang.org/std/error/trait.Error.html)
- [`std::panic` 模块文档](https://doc.rust-lang.org/std/panic/index.html)
- [`thiserror`（docs.rs）](https://docs.rs/thiserror)
- [`anyhow`（docs.rs）](https://docs.rs/anyhow)
