# 3.4 泛型与 Trait

> **对应原书**：Ch 10.1（Generic Data Types）、Ch 10.2（Traits）、Appendix C（Derivable Traits）

**核心结论**：泛型解决「代码复用」，Trait 解决「行为抽象与约束」。与 `enum`（封闭变体、按操作切分）互补，Trait 承担的是**开放扩展（按类型切分）**；默认在编译期通过**按需单态化（Monomorphization）**展开为具体类型代码，实现零运行期抽象成本。

---

## 一、设计哲学：组合优于继承与零成本抽象

1. **二维矩阵的另一半（Expression Problem）**：[3.2](/rust/03-types-and-traits/02-enums) 的 `enum + match` 适合变体封闭的场景；当你需要**开放扩展**——允许未来或下游库不断接入未知新类型，且不修改既有逻辑时，就用 **Trait**。
2. **数据与行为彻底解耦**：Trait 不携带字段，只约定能力。你可以为标准库类型实现自己定义的 Trait，也可以为自定义类型实现标准库 Trait，无需任何继承层级。
3. **零成本抽象（单态化）**：Rust 的泛型不是运行期类型擦除（装箱/查表），而是在编译期把泛型代码按实际用到的具体类型复制展开——高层泛型写法最终编译出与手写具体类型完全等价的机器码。

---

## 二、泛型语法、单态化与动态分发触发

### 1. 函数、结构体、枚举与方法中的泛型

泛型参数用尖括号 `<T>` 声明（惯例用大写短字母 `T`、`U`、`K`、`V`）：

```rust
// 1. 泛型函数（不加 Trait 约束时，函数体内几乎不能对 T 做任何具体操作）
fn largest<T: PartialOrd>(list: &[T]) -> &T {
    let mut max = &list[0];
    for item in list {
        if item > max {
            max = item;
        }
    }
    max
}

// 2. 泛型结构体：单参数要求两字段同类型；多参数允许异构
struct Point<T, U> {
    x: T,
    y: U,
}

// 3. 泛型 impl 与具体类型特化
impl<T, U> Point<T, U> {
    // 方法也可以声明独立于结构体的泛型参数
    fn mixup<V, W>(self, other: Point<V, W>) -> Point<T, W> {
        Point { x: self.x, y: other.y }
    }
}

// 只为 Point<f32, f32> 提供的方法，其他类型不可调用
impl Point<f32, f32> {
    fn distance_from_origin(&self) -> f32 {
        (self.x.powi(2) + self.y.powi(2)).sqrt()
    }
}
```

> 注意区分两处尖括号：`impl<T>` 里的 `<T>` 是**声明**泛型参数，`Point<T>` 里的 `<T>` 是**使用**该参数。

### 2. 单态化（Monomorphization）：编译后长什么样？

所谓单态化，就是编译器在 MIR 阶段**按实际调用到的具体类型，把泛型代码复制展开成多个独立版本**（用几个生成几个，未用到的类型组合不会编进二进制）。

例如下面这段源码：

```rust
let a = Some(5i32);
let b = Some(3.14f64);
let m1 = largest(&[1, 3, 2]);
let m2 = largest(&['a', 'z', 'm']);
```

编译后在概念上等价于手写了以下具体类型与函数（Release 模式下还会进一步内联）：

```rust
// 编译期展开伪代码
enum Option_i32 { Some(i32), None }
enum Option_f64 { Some(f64), None }

fn largest_i32(list: &[i32]) -> &i32 { /* ... */ }
fn largest_char(list: &[char]) -> &char { /* ... */ }

let a = Option_i32::Some(5i32);
let b = Option_f64::Some(3.14f64);
let m1 = largest_i32(&[1, 3, 2]);
let m2 = largest_char(&['a', 'z', 'm']);
```

- **收益**：无装箱、无虚表跳转、可被 LLVM 彻底内联，运行期性能零损耗。
- **代价**：泛型实例化组合过多会导致**编译变慢**与**二进制体积膨胀（Code Bloat）**。

### 3. 何时触发动态分发（`dyn Trait`）？

需要把不同具体类型放进同一个容器、在运行期分支返回不同类型、或刻意抑制代码膨胀时，在指针背后加上 **`dyn`** 即可切换为动态分发：

```rust
// 1. 异构集合：同一个 Vec 混装不同具体类型
let items: Vec<Box<dyn Summary>> = vec![Box::new(post), Box::new(article)];

// 2. 运行期分支返回不同类型（-> impl Summary 编译不过，必须 dyn）
fn pick(is_post: bool) -> Box<dyn Summary> {
    if is_post { Box::new(post) } else { Box::new(article) }
}

// 3. 参数显式动态分发，函数体只编译一份
fn print_one(item: &dyn Summary) {
    println!("{}", item.summarize());
}
```

> **没有运行时怎么做到运行期查表？** 动态分发不依赖 GC 或语言运行时——编译器在只读数据段（`.rodata`）为每对 `(具体类型, Trait)` 静态生成函数指针表（vtable），运行期通过 16 字节胖指针 `(data_ptr, vtable_ptr)` 加 CPU 原生间接调用指令完成派发，且不污染 `struct` 本体布局（完整机制详见 [7.3 OOP 与动态分发](/rust/07-abstractions/03-oop-dispatch)）。

---

## 三、Trait 定义、默认实现与孤儿规则

### 1. 定义、实现与作用域要求

```rust
pub trait Summary {
    // 必需实现的方法
    fn summarize_author(&self) -> String;

    // 默认实现：可以直接调用同一 Trait 内的其他方法
    fn summarize(&self) -> String {
        format!("(Read more from {}...)", self.summarize_author())
    }
}

pub struct Post {
    pub author: String,
    pub content: String,
}

impl Summary for Post {
    fn summarize_author(&self) -> String {
        format!("@{}", self.author)
    }
    // 未重写 summarize，自动沿用默认实现
}
```

> **作用域、链式调用与重名解析**：调用某类型的 Trait 方法时，**必须把该 Trait `use` 引入当前作用域**；引入后即可零入侵地在原结构体上 `.` 链式调用（只要上一步返回值也实现了下一步方法）。结构体固有方法（`impl Foo`）优先级高于 Trait 方法；若两个 Trait 存在同名方法，用全限定语法 `TraitA::foo(&x)` 消歧。

### 2. 一致性（Coherence）与孤儿规则（Orphan Rule）

Rust 规定：只有当 **Trait** 或 **目标类型** 至少有一个定义在当前 crate 时，才允许写 `impl Trait for Type`。

- ✅ 为本地结构体 `Post` 实现标准库 `Display`（类型在本地）。
- ✅ 为标准库 `Vec<T>` 实现本地 Trait `Summary`（Trait 在本地）。
- ❌ 在自己的 crate 里为标准库 `Vec<T>` 实现标准库 `Display`（两者都在外部，直接报错 `E0117`）。

**为什么要有这条限制？** 如果允许任意第三方库给外部类型实现外部 Trait，当你的项目同时引入两个都给 `Vec<T>` 实现了 `Display` 的依赖时，编译器将无法决定调用哪一个，破坏全局一致性。

**标准绕法（Newtype 模式）**：用单字段元组结构体把外部类型包一层变成“本地类型”，零运行期开销：

```rust
use std::fmt;

struct Wrapper(Vec<String>); // 本地类型

impl fmt::Display for Wrapper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}]", self.0.join(", "))
    }
}
```

---

## 四、Trait Bound、`impl Trait` 与条件实现

### 1. 参数位置：`impl Trait` vs 完整 Trait Bound

```rust
// 写法 A（语法糖）：允许 a 和 b 是实现了 Summary 的不同具体类型
fn notify_any(a: &impl Summary, b: &impl Summary) {}

// 写法 B（完整泛型）：强制 a 和 b 必须是完全相同的具体类型 T
fn notify_same<T: Summary>(a: &T, b: &T) {}

// 多重约束用 +，约束较多时用 where 子句提升可读性
fn process<T, U>(t: &T, u: &U) -> i32
where
    T: Summary + Clone,
    U: Clone + std::fmt::Debug,
{
    0
}
```

### 2. 返回位置：`-> impl Trait` 的隐藏陷阱

函数返回 `-> impl Summary` 表示“返回一个实现了 `Summary` 的某个不透明具体类型”，常用于隐藏极其冗长的闭包或迭代器类型。

**硬限制**：即便返回签名写的是 `-> impl Summary`，函数体内也**只能返回单一具体类型**，不能在 `if/else` 里分别返回 `Post` 和 `Article`（因为编译期单态化需要唯一确定的返回大小）。确实需要返回多种类型时，必须改用 `Box<dyn Summary>`。

### 3. 条件实现（Conditional `impl`）

只在泛型参数满足特定 Trait 约束时，才赋予结构体额外方法：

```rust
impl<T: std::fmt::Display + PartialOrd> Pair<T> {
    fn cmp_display(&self) { /* 只有可打印且可比较的 Pair 才有此方法 */ }
}
```

---

## 五、覆盖实现（Blanket Implementation）

**覆盖实现**指的是：不针对某一个具体结构体，而是**为所有满足特定约束的泛型类型 `T`，批量实现另一个 Trait**。

标准库中大量“实现 A 自动白嫖 B”的能力，既不是编译器魔法，也不是语法糖，全都是靠普通的 Blanket Impl 写出来的：

```rust
// 示例 1：只要你实现了 Display，就自动获得 .to_string()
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

### 编译器如何解析与编译 Blanket Impl？

一个常见误解是：`u64` 能匹配几十个 `Into<U>`，编译后是不是生成了几十个函数，或者在运行期查表？**都不是**——整个过程 100% 发生在编译期，走三步闭合：

1. **双向类型推导**：根据接收方上下文（如 `let id: UserId = 42u64.into();` 或函数形参）确定目标类型 `U = UserId`；若推导不出直接报 `E0282`。
2. **静态 Trait 解析**：匹配 `u64: Into<UserId>` → 命中上面的 Blanket Impl → 验证 `UserId: From<u64>` 成立。
3. **按需单态化 + 内联**：只为**实际调用到的组合**生成具体函数，Release 模式下往往直接内联抹平：

```rust
// 源码
let id: UserId = 42u64.into();
// 展开后（静态分发，零查表）
let id: UserId = <UserId as From<u64>>::from(42u64);
// LLVM 内联后直接等价于
let id: UserId = UserId(42u64);
```

---

## 六、高频标准库 Trait 实战用法

### 1. 调试与展示：`Debug` vs `Display`

- `Debug`：几乎所有自定义类型都加 `#[derive(Debug)]`，供 `{:?}` / `{:#?}` 调试输出。
- `Display`：不能 derive，需手写，供 `{}` 面向用户展示；实现后通过 Blanket Impl 自动获得 `.to_string()`。

```rust
use std::fmt;

#[derive(Debug)]
struct Point { x: i32, y: i32 }

impl fmt::Display for Point {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "({}, {})", self.x, self.y)
    }
}

let p = Point { x: 1, y: 2 };
println!("{p:?}");     // Point { x: 1, y: 2 }
println!("{p}");       // (1, 2)
let s = p.to_string(); // "(1, 2)"
```

### 2. 复制语义：`Clone` vs `Copy`

```rust
#[derive(Clone)]       // 含堆资源（String），只能显式 u1.clone() 深拷贝
struct User { name: String }

#[derive(Copy, Clone)] // 纯栈小数据，赋值自动按位拷贝不 Move（Copy 要求先有 Clone）
struct Tick { price: i64, qty: u32 }
```

> **Supertrait 冒号语法**：标准库定义 `pub trait Copy: Clone {}` 里的冒号**不是 OOP 继承**（Trait 无字段、不复用内存布局），而是**前置约束**（等价于 `where Self: Clone`）——任何实现 `Copy` 的类型必须先实现 `Clone`。多重前置约束用 `+` 连接（如 `pub trait Ord: Eq + PartialOrd`）。

### 3. 相等、排序与哈希：`PartialEq` / `Eq` / `PartialOrd` / `Ord` / `Hash`

Rust 把数学里的等价关系、偏序与全序直接编码进了 Trait 层次，为集合与排序算法提供编译期契约：

- **`PartialEq`（部分等价）**：提供 `==` / `!=`，满足对称性与传递性，但**不要求自反性**（允许 `x != x`）。
- **`Eq`（完全等价）**：无方法的纯标记 Trait（`trait Eq: PartialEq {}`），额外承诺 `a == a` 恒成立；`HashMap` / `HashSet` 的键必须实现 `Eq`。
- **`PartialOrd`（偏序）**：提供 `<` `<=` `>` `>=`（`partial_cmp -> Option<Ordering>`），允许两值无法比较大小。
- **`Ord`（全序）**：在 `Eq + PartialOrd` 上承诺任意两值必能分出大小（`cmp -> Ordering`）；`vec.sort()`、`BTreeMap` 键、`BinaryHeap` 均要求 `Ord`。
- **`Hash`**：将字段依次喂给 `Hasher`，配合 `Eq` 作为 `HashMap` / `HashSet` 键（强契约：`a == b ⇒ hash(a) == hash(b)`）。

```rust
// 当 HashMap/HashSet 键 → 需 PartialEq + Eq + Hash
// 用 .sort() 或当 BTreeMap 键 → 需 PartialOrd + Ord（默认按字段声明顺序比较）
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Version {
    major: u32,
    minor: u32,
}
```

**为什么含 `f32`/`f64` 的结构体不能 `derive(Eq, Ord, Hash)`？**
- IEEE-754 规定 `NaN != NaN`（破坏 `Eq` 自反性），且 `NaN` 无法与任何数比大小（破坏 `Ord` 全序，排序浮点需用 `v.sort_by(f64::total_cmp)`）；同时 `+0.0 == -0.0` 但底层符号位不同（按位哈希会破坏 `a == b ⇒ hash(a) == hash(b)`）。
- 确实需要把浮点放进 `HashMap` / `BTreeMap` 时，用第三方 crate `ordered-float`（`OrderedFloat<f64>` 或 `NotNan<f64>`）包裹。

### 4. 默认值：`Default`

```rust
#[derive(Default)]
struct Config {
    host: String, // ""
    port: u16,    // 0
    debug: bool,  // false
}

// 1. 只填关心的字段，其余用默认值补齐
let cfg = Config { port: 8080, ..Default::default() };
// 2. 配合 Option / HashMap Entry API
let n: i32 = None.unwrap_or_default();
map.entry("hits").or_default();
```

### 5. 类型转换与借用视图

`From` / `Into`、`TryFrom` / `TryInto`、`AsRef` / `Borrow` 等转换 Trait 体系完整收束在下一篇 [3.5 类型转换](/rust/03-types-and-traits/05-type-conversions)。

### 6. 为什么高频 Trait 多用 `#[derive]`？（四层获取机制）

Rust 拒绝像 Java/Python 那样给所有对象默认自带 `equals`/`hashCode`/`toString`（无运行期反射、坚持零成本不生成无用机器码、且按字段机械生成未必符合安全语义）。同时，普通泛型（Blanket Impl）看不到结构体内部有哪些字段，因此必须由**编译期过程宏 `#[derive(...)]`** 读取字段 AST 自动展开样板代码（`Debug`/`Clone`/`PartialEq` 等无需 `use` 是因为已进 Prelude）。

全部高频 Trait 按获得方式分为清晰四层：

- **1. 编译器自动推导（Auto Trait）**：什么都不用写，所有字段满足即自动满足 → `Send`、`Sync`、`Unpin`。
- **2. `#[derive]` 过程宏**：依赖字段结构，且有唯一机械展开规则 → `Debug`、`Clone`、`Copy`、`PartialEq`/`Eq`、`PartialOrd`/`Ord`、`Hash`、`Default`（第三方库如 `serde`、`clap`、`thiserror` 同样享受一等公民体验）。
- **3. Blanket Impl（覆盖实现）**：不看字段，纯靠已有 Trait A 推出 Trait B → `Display → ToString`、`From → Into`、`TryFrom → TryInto`。
- **4. 手写 `impl`**：无唯一机械规则，取决于业务意图 → `Display`、`From`/`TryFrom`、`Iterator`、`Drop`、`Deref`、`FromStr`。

---

## 七、高频编译报错速查

- **`E0369` / `E0277`（泛型参数不支持某运算或方法）**：泛型函数体内用了 `>`、`+` 或 `{:?}` 但未声明约束 → 在 `<T: ...>` 或 `where` 中补齐对应 Trait（如 `PartialOrd`、`Debug`）。
- **`E0599`（找不到方法，提示 Trait 未引入）**：类型确实实现了该 Trait，但当前文件没 `use` 该 Trait → 补上 `use path::ToTrait;`。
- **`E0117`（违反孤儿规则）**：试图为外部类型实现外部 Trait → 用 Newtype 元组结构体包裹后再实现。
- **`E0308`（`-> impl Trait` 分支返回不同类型）**：`if/else` 返回了两种实现了同一 Trait 的不同结构体 → 统一返回类型、用 `enum` 包装，或改为 `Box<dyn Trait>`。
