# 4.3 Trait 行为契约

> **核心结论**：普通类型规定数据的物理形状，**Trait 本身不是数据类型**，而是跨过内存布局、从「行为与能力契约」维度对类型做二次锚定与分类的机制。它既承担泛型的编译期能力门槛，也支持零侵入的开放扩展；配合孤儿规则与覆盖实现，在无继承层级的前提下维持了整个生态的全局一致性。

---

## 1. 契约的建立与使用：定义、实现与能力门槛

在 [4.2 Rust 类型全景与泛型](/rust/04-type-system/02-types-and-generics) 中，所有具体类型按内存形状完成了第一层分类；但内存布局截然不同的类型（如 4 字节栈上 `i32` 与 24 字节 `String`），常常需要对齐到同一套操作接口（`==`、`+`、格式化输出），纯泛型函数也需要声明“传进来的 `T` 必须具备何种能力”。

**Trait** 正是 Rust 对类型能力的归类契约：它不携带任何数据字段，既可以约定“类型必须提供哪些方法”，也可以作为无方法的编译期性质标记（如 `Copy`、`Sized`）。因为 Trait 没有固定内存形状，你不能拿它直接声明变量（`let x: Summary;` 非法），而是在编译期用它筛选和约束类型。

### 1.1 定义、默认实现与作用域要求

Trait 可以只声明最小核心方法，再基于核心方法提供默认实现——实现方只需补齐核心逻辑，即可免费获得整套衍生能力：

```rust
pub trait Summary {
    // 必需实现的核心方法
    fn summarize_author(&self) -> String;

    // 默认实现：可直接调用同一 Trait 内的其他方法
    fn summarize(&self) -> String {
        format!("(Read more from {}...)", self.summarize_author())
    }
}

pub struct Post {
    pub author: String,
    pub content: String,
}

// 数据布局（struct）与行为契约（impl Trait）彻底解耦
impl Summary for Post {
    fn summarize_author(&self) -> String {
        format!("@{} ", self.author)
    }
    // 未重写 summarize，自动沿用默认实现
}
```

> **作用域要求**：调用某类型的 Trait 方法时，**必须把该 Trait 通过 `use` 引入当前作用域**（标准库 Prelude 中的高频 Trait 已默认引入）。这防止了不同库给同一类型挂载同名方法时产生静默劫持。

### 1.2 作为泛型的能力门槛：Trait Bound、`where` 与 `impl Trait`

接回 [4.2](/rust/04-type-system/02-types-and-generics) 留下的缺口：纯泛型 `fn largest<T>(list: &[T])` 无法对未知的 `T` 使用 `>`，必须在泛型参数上声明 Trait 约束（Trait Bound），把检查前移到函数定义处：

```rust
// 1. 完整 Trait Bound：强制 a 和 b 必须是完全相同的具体类型 T
fn notify_same<T: Summary>(a: &T, b: &T) {
    println!("{} / {}", a.summarize(), b.summarize());
}

// 2. 参数位置 impl Trait（语法糖）：允许 a 和 b 是实现了 Summary 的不同具体类型
fn notify_any(a: &impl Summary, b: &impl Summary) {
    println!("{} / {}", a.summarize(), b.summarize());
}

// 3. 多重约束用 +，约束较多时用 where 子句保持函数头整洁
fn process<T, U>(t: &T, u: &U) -> usize
where
    T: Summary + Clone,
    U: Clone + std::fmt::Debug,
{
    let _ = (t.clone(), u);
    0
}
```

- **返回位置 `-> impl Trait`**：表示“返回一个实现了该 Trait 的不透明具体类型”，常用于隐藏冗长的闭包或迭代器类型。注意其硬限制：**编译期单态化要求返回大小唯一确定，因此函数体所有分支只能返回同一种具体类型**；若需在运行期分支返回不同类型，须改为 `Box<dyn Trait>`（详见 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。
- **条件实现（Conditional `impl`）**：只在泛型参数满足特定契约时，才为结构体赋予额外方法：

```rust
struct Pair<T> {
    x: T,
    y: T,
}

impl<T: std::fmt::Display + PartialOrd> Pair<T> {
    fn cmp_display(&self) {
        if self.x >= self.y {
            println!("最大成员是 x = {}", self.x);
        } else {
            println!("最大成员是 y = {}", self.y);
        }
    }
}
```

---

## 2. 把契约写精确：接口设计中的三个真实难题

基础 Trait 解决了“有没有某个方法”，但真到设计通用库接口时，会在**定义端、扩展端、调用端**分别撞上三个实际问题。

### 2.1 定义端：方法签名里待定的类型占位 → 关联类型

承接 [4.2](/rust/04-type-system/02-types-and-generics) 对 `type`（给类型起名字）的认知：除了在外部起类型别名，`type` 还可以写在 `trait` 大括号内部，声明一个**暂不写等号右边的类型占位符**——即**关联类型（Associated Type）**。

它存在的根本理由在**接口定义方**：标准库作者定义 `trait Iterator` 时，你的具体容器还没出生——`Vec<i32>` 想吐出 `i32`，`String::chars` 想吐出 `char`，文件按行读想吐出 `Result<String, Error>`。静态强类型不允许在 `fn next(&mut self) -> Option<???>` 里留空，因此必须先在接口里挖一个类型占位符 `type Item;`：

```rust
// 1. 定义方：在 Trait 内留出待定类型占位符 Item
pub trait Iterator {
    type Item;
    fn next(&mut self) -> Option<Self::Item>;
}

// 2. 实现方：填入真实类型（关联类型只服务于对外方法签名，与结构体内部有几个字段无关）
struct OrderCursor {
    page_size: usize,
    current_page: usize,
    buffer: Vec<u64>,
}

impl Iterator for OrderCursor {
    type Item = u64; // 无论内部有多少字段，对外只决定 next() 吐出什么

    fn next(&mut self) -> Option<Self::Item> {
        self.buffer.pop()
    }
}

// 3. 调用方与默认方法：通过 I::Item / Self::Item 直接引用实现方填入的类型
fn first_item<I: Iterator>(mut iter: I) -> Option<I::Item> {
    iter.next()
}
```

在工程中，绝大多数 Trait 不需要关联类型；需要时通常也就 1–2 个，集中用于表达“由实现者唯一决定的产出或错误类型”（如 `Iterator::Item`、`Future::Output`、`TryFrom::Error`、`FromStr::Err`）。泛型约束里若要限定关联类型，写法为 `I: Iterator<Item = u64>`。

### 2.2 扩展端：运算符重载与默认泛型参数

Rust 的 `+`、`-`、`*`、`/`、`[]` 等运算符并非编译器硬编码特权，而是 [`std::ops`](https://doc.rust-lang.org/std/ops/) 模块中的普通 Trait。以加法 [`Add`](https://doc.rust-lang.org/std/ops/trait.Add.html) 为例：

```rust
pub trait Add<Rhs = Self> { // 默认泛型参数：不写 Rhs 时默认等于 Self
    type Output;
    fn add(self, rhs: Rhs) -> Self::Output;
}
```

默认泛型参数 `Rhs = Self` 兼顾了两种场景：

- **95% 的同类型运算**：`impl Add for Point` 无需写 `<Point>`，保持签名干净；
- **5% 的异构运算**：需要支持“毫米 + 米”时，只需显式覆写默认参数 `impl Add<Meters> for Millimeters`：

```rust
use std::ops::Add;

struct Millimeters(u32);
struct Meters(u32);

impl Add<Meters> for Millimeters {
    type Output = Millimeters;

    fn add(self, other: Meters) -> Millimeters {
        Millimeters(self.0 + other.0 * 1000)
    }
}
```

### 2.3 依赖与调用端：Supertrait 前置约束与完全限定语法（UFCS）

- **Supertrait（前置能力约束）**：写 `pub trait Copy: Clone {}` 或 `trait OutlinePrint: std::fmt::Display` 时，冒号**绝不是 OOP 继承**（Trait 没有字段、不复用内存布局），它只是 `where Self: Display` 的简写——声明“想签下这份契约，必须先具备前置能力”，因此 `OutlinePrint` 的默认实现里可以直接调用 `self.to_string()`。多重前置约束用 `+` 连接（如 `pub trait Ord: Eq + PartialOrd`）。
- **完全限定语法（UFCS）**：当固有方法与多个 Trait 方法重名时，结构体固有方法优先级最高；想明确调用某个 Trait 的实现时需显式消歧——带 `self` 的方法可写 `Trait::method(&x)`，**无 `self` 的关联函数**必须用 `<Type as Trait>::func()` 完整指名：

```rust
trait Animal {
    fn baby_name() -> &'static str;
}

struct Dog;
impl Dog { fn baby_name() -> &'static str { "Spot" } }
impl Animal for Dog { fn baby_name() -> &'static str { "puppy" } }

assert_eq!(Dog::baby_name(), "Spot");
assert_eq!(<Dog as Animal>::baby_name(), "puppy"); // 明确走 Animal 契约
```

---

## 3. 生态级的秩序与复用：孤儿规则与覆盖实现

### 3.1 一致性（Coherence）与孤儿规则（Orphan Rule）

既然允许在 `struct` 定义之外任意 `impl Trait`，如果两个第三方依赖都给标准库的 `Vec<T>` 实现了 `Display`，编译器该听谁的？

Rust 用**孤儿规则**从编译期根绝全局冲突：**`impl Trait for Type` 中的 Trait 和目标类型，至少有一个必须定义在当前 crate 中。**

- ✅ 为本地结构体 `Post` 实现标准库 `Display`（类型在本地）。
- ✅ 为标准库 `Vec<T>` 实现本地 Trait `Summary`（Trait 在本地）。
- ❌ 在自己的 crate 中为标准库 `Vec<T>` 实现标准库 `Display`（两者皆在外部，报错 `E0117`）。

需要绕过孤儿规则时，直接复用 [4.2](/rust/04-type-system/02-types-and-generics) 的 **Newtype 模式**——用单字段元组结构体把外部类型包一层变成“本地类型”，零运行期开销：

```rust
use std::fmt;

struct Wrapper(Vec<String>); // 本地新类型

impl fmt::Display for Wrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]", self.0.join(", "))
    }
}
```

### 3.2 覆盖实现（Blanket Implementation）

**覆盖实现**指的是：不针对单个具体类型，而是**为所有满足约束 A 的泛型类型 `T`，批量实现另一个 Trait B**。标准库里大量“实现 A 自动白捡 B”的能力，全都是靠普通 Blanket Impl 写出来的，并非编译器黑魔法：

```rust
// 示例 1：只要实现 Display，就自动获得 .to_string()
impl<T: std::fmt::Display> ToString for T {
    fn to_string(&self) -> String { /* ... */ }
}

// 示例 2：只要 U 实现了 From<T>，T 就自动获得 Into<U>
impl<T, U> Into<U> for T
where
    U: From<T>,
{
    fn into(self) -> U {
        U::from(self)
    }
}
```

**编译器如何处理 Blanket Impl？** 整个解析 100% 发生在编译期，绝不在运行期查表，也不会为未用到的组合生成冗余代码：

1. **双向类型推导**：根据左侧标注或函数形参确定目标类型（如 `let id: UserId = 42u64.into();` 推出 `U = UserId`）；
2. **静态 Trait 解析**：匹配 `u64: Into<UserId>` → 命中 Blanket Impl → 验证 `UserId: From<u64>` 成立；
3. **按需单态化 + 内联**：仅展开实际调用的组合，Release 下常直接内联等价于 `UserId(42u64)`。

---

## 4. 标准库核心基础 Trait 图谱与获取机制

日常开发高频接触的标准库 Trait 可按能力维度归为五类（转换类 Trait 完整收束在下一篇 [4.4 类型转换](/rust/04-type-system/04-type-conversions)）：

### 4.1 可观察（格式化）：`Debug` 与 `Display`

- **`Debug`**：面向开发者调试，几乎所有自定义类型都应加 `#[derive(Debug)]`，供 `{:?}` / `{:#?}` 输出。
- **`Display`**：面向用户展示，无法派生需手写；实现后通过 Blanket Impl 自动获得 `.to_string()`。

```rust
use std::fmt;

#[derive(Debug)]
struct Point { x: i32, y: i32 }

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.x, self.y)
    }
}
```

### 4.2 可复制（值语义）：`Clone` 与 `Copy`

- **`Clone`**：显式调用 `.clone()` 复制数据（允许触发堆分配等任意开销）。
- **`Copy`**：无方法的纯标记 Trait（`pub trait Copy: Clone {}`），声明类型可按位浅拷贝，赋值与传参时不发生所有权 Move（仅适用于纯栈且无自定义 `Drop` 的类型；与所有权的交互详见 [5.1 所有权与 Drop](/rust/05-memory/01-ownership)）。

### 4.3 可比较与可哈希：`PartialEq` / `Eq` / `PartialOrd` / `Ord` / `Hash`

Rust 将数学中的等价关系、偏序与全序直接编码为 Trait 层次：

- **`PartialEq`**（`==` / `!=`）：满足对称与传递，不要求自反（允许 `x != x`）。
- **`Eq`**（`trait Eq: PartialEq {}`）：纯标记 Trait，额外承诺 `a == a` 恒成立；`HashMap` / `HashSet` 键必需。
- **`PartialOrd`**（`<` `<=` `>` `>=`，`partial_cmp -> Option<Ordering>`）：允许两值不可比较。
- **`Ord`**（`trait Ord: Eq + PartialOrd`，`cmp -> Ordering`）：全序；`slice::sort`、`BTreeMap` 键与 `BinaryHeap` 必需。
- **`Hash`**：配合 `Eq` 作为哈希表键（强契约：`a == b ⇒ hash(a) == hash(b)`）。

```rust
// 当 HashMap/HashSet 键 → PartialEq + Eq + Hash
// 用 .sort() 或当 BTreeMap 键 → PartialOrd + Ord（默认按字段声明顺序比较）
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Version {
    major: u32,
    minor: u32,
}
```

> **为什么含 `f32` / `f64` 的结构体不能 `derive(Eq, Ord, Hash)`？** IEEE-754 规定 `NaN != NaN`（破坏 `Eq` 自反性与 `Ord` 全序；浮点排序可用 `v.sort_by(f64::total_cmp)`），且 `+0.0 == -0.0` 但符号位不同（破坏哈希一致契约）。确实需要把浮点作 Map 键时，使用 [`ordered-float`](https://docs.rs/ordered-float) 包装。

### 4.4 默认值：`Default`

```rust
#[derive(Default)]
struct Config {
    host: String, // ""
    port: u16,    // 0
    debug: bool,  // false
}

let cfg = Config { port: 8080, ..Default::default() };
```

### 4.5 标记 Trait（Marker Trait）与四层获取机制

`Copy`、`Eq`、`Sized`，以及后续并发模块的 `Send` / `Sync`（见 [6.1 线程模型与通道](/rust/06-concurrency/01-threads)），都是**没有任何方法、仅在编译期表达类型性质的标记 Trait**——这正是 [4.1](/rust/04-type-system/01-evolution-and-bounds) 演进第 5 阶段把内存与并发规则编进类型系统的落地载体。

全部高频 Trait 按获得方式可分为清晰四层：

1. **编译器自动推导（Auto Trait）**：所有字段满足即自动满足，无需手写 → `Send`、`Sync`、`Unpin`。
2. **`#[derive]` 过程宏**：依赖字段结构且有唯一机械展开规则 → `Debug`、`Clone`、`Copy`、`PartialEq`/`Eq`、`PartialOrd`/`Ord`、`Hash`、`Default`（编译期过程宏原理详见 `8.4 宏与元编程`）。
3. **Blanket Impl（覆盖实现）**：由已有 Trait A 自动推出 Trait B → `Display → ToString`、`From → Into`、`TryFrom → TryInto`。
4. **手写 `impl`**：依赖具体业务语义 → `Display`、`From`/`TryFrom`、`Iterator`、`Drop`、`Deref`、`FromStr`。

---

## 5. 高频编译报错速查

- **`E0369` / `E0277`（泛型参数不支持某运算或方法）**：泛型函数体内用了 `>`、`+` 或 `{:?}` 但未声明约束 → 在 `<T: ...>` 或 `where` 中补齐对应 Trait。
- **`E0599`（找不到方法，提示 Trait 未引入）**：类型已实现该 Trait，但当前模块未 `use` → 补上 `use path::ToTrait;`。
- **`E0117`（违反孤儿规则）**：试图为外部类型实现外部 Trait → 用 Newtype 包裹后再实现。
- **`E0308`（`-> impl Trait` 分支返回不同类型）**：`if/else` 返回了两种不同具体类型 → 统一返回类型、用 `enum` 包装，或改为 `Box<dyn Trait>`。

---

既然不同形状的类型能通过 Trait 对齐到统一行为，那么“把一种类型安全地转成另一种类型”同样可以收归为标准 Trait 契约——下一篇 [4.4 类型转换](/rust/04-type-system/04-type-conversions) 将用这套契约收束整个类型系统模块。

---

## 官方文档与参考链接

- [The Rust Reference — Traits](https://doc.rust-lang.org/reference/items/traits.html)
- [`std::fmt` 格式化模块](https://doc.rust-lang.org/std/fmt/index.html)
- [`std::ops` 运算符 Trait 模块](https://doc.rust-lang.org/std/ops/index.html)
- [`std::cmp` 比较与排序 Trait 模块](https://doc.rust-lang.org/std/cmp/index.html)
- [`std::marker` 标记 Trait 模块](https://doc.rust-lang.org/std/marker/index.html)
