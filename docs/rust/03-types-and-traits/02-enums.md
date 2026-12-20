# 3.2 枚举与匹配

> **对应原书**：Ch 6（Enums and Pattern Matching）

**核心结论**：Rust 的 `enum` 不是 C 风格的整数常量表，而是可携带不同载荷的**代数和类型（Tagged Union）**。配合 `Option<T>` 与编译器强制的**穷尽性 `match`**，Rust 彻底取消了 `null`，并把“漏处理状态分支”从运行期故障前移为编译错误。

---

## 一、设计哲学：代数数据类型（ADT）与“让非法状态无法表示”

把 `struct` 和 `enum` 放在一起看，就能看清 Rust 的数据建模核心：

- **`struct` 是积类型（Product Type）**：同时拥有字段 A **且** 字段 B（状态空间是 A × B）。
- **`enum` 是和类型（Sum Type）**：同一时刻只能是变体 A **或** 变体 B（状态空间是 A + B）。

### 1. 让非法状态在类型层无法构造

传统写法常用一个 `struct` 塞进 `kind` 标志位和一堆可选字段（如 `ipv4_bytes` + `ipv6_str`），靠注释和运行期 `if` 祈祷调用方不要同时填两个或填错。用 `enum` 建模后，每个变体只携带自己合法的数据，**非法组合根本写不出来**。

### 2. 为什么 Rust 取消了 `null`？

空引用的发明者 Tony Hoare 称 `null` 为“十亿美元错误”——问题不在于“值可能不存在”，而在于**类型系统允许任何引用暗藏 `null`**，导致你把可能为空的值当成非空值用，直到线上炸出空指针崩溃。

Rust 的解法是用标准库枚举 `Option<T>` 把“可能为空”显式写进类型：`T` 保证一定有值，`Option<T>` 明确表示可能为 `None`。编译器禁止把 `Option<T>` 直接当 `T` 用，强迫你在编译期先处理空值分支。

---

## 二、枚举定义、方法与内存布局

### 1. 携带异构载荷的变体

枚举的每个变体都可以拥有完全不同的数据结构（无数据、元组、具名字段），且同样支持 `impl` 块定义方法：

```rust
enum Message {
    Quit,                       // 类单元变体
    Move { x: i32, y: i32 },    // 具名字段变体
    Write(String),              // 单值元组变体
    ChangeColor(u8, u8, u8),    // 多值元组变体
}

impl Message {
    fn handle(&self) {
        match self {
            Message::Quit => println!("退出"),
            // 具名字段变体：按字段名解构（与声明顺序无关）
            Message::Move { x, y } => println!("移动到 ({x}, {y})"),
            // 单值 / 多值元组变体：按位置依次绑定
            Message::Write(text) => println!("文本: {text}"),
            Message::ChangeColor(r, g, b) => println!("RGB({r}, {g}, {b})"),
        }
    }
}
```

> 每个元组变体名同时也是一个**构造函数**：`Message::Write` 本身可以直接当作 `fn(String) -> Message` 传给高阶函数。

### 2. 为什么要给枚举写 `impl`？（封闭继承的零成本替代）

在传统语言里，`enum` 只是带名字的整数常量；但在 Rust 里，`enum + impl` 本质上是**“封闭类继承体系（1 个基类 + 固定几个子类）”的零成本替代品**：

- **把散落的 `match` 收口为方法**：标准库 `Option<T>` 的 `.unwrap_or()` / `.map()` 就是写在 `impl<T> Option<T>` 里的方法；业务里的状态机（`OrderState::can_cancel()`）、AST 求值（`Expr::eval()`）、错误策略（`AppError::http_status()`）同理——数据布局留在栈上，无堆分配、无虚表跳转。
- **高频解构技巧**：可用 `..` 或 `_` 忽略不关心的字段（如 `Message::Move { x, .. }`、`Message::ChangeColor(r, ..)`）；在 `&self` 方法中 `match self` 会自动借用内部字段而不会 Move。
- **选型边界（Expression Problem）**：
  - **变体集合封闭已知、经常新增操作**（状态机、协议指令、AST、领域错误）→ 用 **`enum + impl + match`**（按操作“按列切分”，新增变体时有编译期穷尽保护）。
  - **变体集合开放、需要外部不断接入未知类型**（插件系统、抽象存储引擎）→ 用 **`Trait` / `dyn Trait`**（按类型“按行切分”，见 [3.4 泛型与 Trait](/rust/03-types-and-traits/04-generics-traits) 与 [7.3 OOP 与动态分发](/rust/07-abstractions/03-oop-dispatch)）。

### 3. 内存布局与 Niche（空位）优化

- **常规布局**：`enum` 在内存里是一个**标签联合体（Tagged Union）**，总大小 ≈ `判别式（tag） + 最大变体的载荷大小 + 对齐填充`。因此若某个极少用到的变体特别大，会拖大整个枚举的栈占用（常见优化是用 `Box<LargeData>` 把大变体搬到堆上，见 `4.3 智能指针`）。
- **Niche（空位）优化**：某些类型存在**不可能合法出现的比特位模式**——例如引用 `&T` 和 `Box<T>` 绝不能是全 0 地址，`NonZeroU32` 绝不能为 0，`bool` 只用 `0`/`1`。编译器会自动把 `Option::None` 编码进这些空位里，**不需要额外 tag 字节**：

```rust
use std::mem::size_of;

assert_eq!(size_of::<&i32>(), 8);         // 64 位平台指针占 8 字节
assert_eq!(size_of::<Option<&i32>>(), 8); // Niche 优化：0 地址表示 None，零额外开销！
```

这意味着 Rust 用 `Option<&T>` 换取编译期空安全，在机器码层面和 C 的可空指针**完全一样大、一样快**。

---

## 三、`Option<T>`：没有 `null` 之后怎么写代码？

`Option<T>` 已内置在 prelude 中，`Some` 和 `None` 无需引入路径即可直接使用：

```rust
enum Option<T> {
    None,
    Some(T),
}
```

- 构造 `None` 时编译器无法推导 `T`，必须显式标注类型：`let absent: Option<i32> = None;`。
- **编译期防线**：`Option<i32>` 与 `i32` 是不同类型，不能直接运算：

```rust
let x: i8 = 5;
let y: Option<i8> = Some(5);
// let sum = x + y; // error[E0277]: cannot add `Option<i8>` to `i8`
```

除了用 `match` 解包，日常高频场景可直接用标准库方法避免样板代码：

- `opt.unwrap_or(0)`：为 `None` 时回退到默认值。
- `opt.unwrap_or_default()`：为 `None` 时回退到 `T::default()`。
- `opt.map(|v| v + 1)`：仅在 `Some` 时变换内部值，`None` 原样透传。
- `opt.is_some()` / `opt.is_none()`：仅判断有无，不取出内部值。

---

## 四、`match` 表达式与穷尽性检查

`match` 按自上而下的顺序把值与模式逐一比对，命中第一条后执行对应分支；整个 `match` 是一个**表达式**，所有分支的求值类型必须一致：

```rust
#[derive(Debug)]
enum UsState { Alabama, Alaska }

enum Coin {
    Penny,
    Nickel,
    Dime,
    Quarter(UsState),
}

fn value_in_cents(coin: Coin) -> u8 {
    match coin {
        Coin::Penny => 1,
        Coin::Nickel => 5,
        Coin::Dime => 10,
        Coin::Quarter(state) => { // 模式匹配同时绑定内部载荷 state
            println!("State quarter from {state:?}!");
            25
        }
    }
}
```

### 1. 穷尽性（Exhaustiveness）是重构安全网

编译器强制要求 `match` 覆盖所有可能情况，漏掉任意一个变体直接报错（`E0004`）。这在大型工程里价值极高：**当你半年后给 `enum` 新增一个变体时，编译器会把全项目所有漏处理的 `match` 精准列出来**，避免静默遗漏。

### 2. 兜底分支：`other` vs `_`

```rust
match dice_roll {
    3 => add_fancy_hat(),
    7 => remove_fancy_hat(),
    other => move_player(other), // 绑定其余所有值
}

match dice_roll {
    3 => add_fancy_hat(),
    _ => (), // 忽略其余所有值，什么也不做
}
```

> **工程提醒**：对自定义业务枚举尽量显式列出所有变体，慎用 `_ => ...`——写上 `_` 虽然省事，但也等于主动关掉了“新增变体时的编译期提醒”。

---

## 五、精简控制流：`if let` 与 `let...else`

### 1. `if let`：只关心一种模式

当只需要处理一个变体、忽略其余所有情况时，`if let` 是去掉 `_ => ()` 样板的语法糖，也可配合 `else` 使用：

```rust
let config_max = Some(3u8);
if let Some(max) = config_max {
    println!("最大值为 {max}");
}
```

**代价**：使用 `if let` 即放弃了 `match` 的穷尽性检查。

### 2. `let...else`：保持主干“Happy Path”扁平

工程中极常见“解包成功就继续往下执行，解包失败立刻提前返回”的场景。用 `if let` 会把主干逻辑塞进缩进块里；用 `let...else` 可以把绑定变量直接留在**外层作用域**：

```rust
fn describe_state_quarter(coin: Coin) -> Option<String> {
    let Coin::Quarter(state) = coin else {
        return None; // else 分支必须发散（return / break / continue / panic!）
    };

    // state 在外层作用域直接可用，主干无需额外缩进
    Some(format!("Quarter from {state:?}"))
}
```

> **硬约束**：`let...else` 的 `else` 块**必须发散**（求值类型为 Never 类型 `!`），即必须通过 `return`、`break`、`continue` 或 `panic!` 离开当前控制流，否则编译器无法保证后续代码里的 `state` 已被初始化。

### 3. 三者选型速查

- **需要处理多个变体，或希望新增变体时编译期强制报错** → 用 **`match`**。
- **只关心单个变体，不匹配时跳过或走简单兜底** → 用 **`if let`（+ `else`）**。
- **解包成功走主干，失败立刻早退（卫语句风格）** → 用 **`let...else`**。

> 更完整的模式语法（守卫、范围、`@` 绑定、可反驳性）统一收束在 `7.3 模式语法`。

---

## 六、高频编译报错速查

- **`E0004`（非穷尽模式）**：`match` 漏掉了某些变体或值域 → 补齐缺失变体，或在确认无需提醒时加 `_ => ...`。
- **`E0308`（分支类型不一致）**：`match` 某分支返回 `i32`、另一分支返回 `()` → 统一各分支表达式类型，检查是否误加末尾分号。
- **`E0308`（`let...else` 未发散）**：`else` 分支写成了普通值而非退出控制流 → 改为 `return` / `break` / `continue` / `panic!`。
- **`E0382`（匹配时移走载荷）**：`match msg { Message::Write(s) => ... }` 会把非 `Copy` 的 `String` 移出 `msg`；若后续还需使用 `msg`，改为 `match &msg` 借用匹配。
