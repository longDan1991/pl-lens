# 4.2 Rust 类型全景与泛型

> **核心结论**：Rust 类型系统的前半壁围绕**内存形状、值域与参数化复用**展开：普通类型给数据固定物理布局，特殊类型（`DST`、`ZST`、`!`）把编译期栈大小约束与控制流发散纳入类型检查，而泛型则是面向编译期的**类型级函数**，通过按需单态化实现零运行时开销的形状复用。

---

## 1. 按数据构造看：具体类型的全景坐标

在深入泛型与契约之前，先从类型系统的高度给 Rust 里所有**具体类型（Concrete Types）**定好坐标，避免把零散语法记成孤岛：

- **标量与物理位宽类型**：精确位宽的有符号/无符号整数（`i8`–`i128`、`isize`、`u8`–`u128`、`usize`）、IEEE-754 浮点（`f32`、`f64`）、`bool` 与 Unicode 标量值 `char`（对应演进第 2 阶段：明确字节宽度与 CPU 指令语义，详见 [2.1 变量与控制流](/rust/02-concepts/01-basics)）。
- **代数复合类型（ADT）**：
  - **积类型（“且”）**：元组 `(T, U)`、定长数组 `[T; N]` 与结构体 `struct`（详见 [3.1 结构体与方法](/rust/03-data-modeling/01-structs)）；
  - **和类型（“或”）**：可携带异构载荷的枚举 `enum`（详见 [3.2 枚举与匹配](/rust/03-data-modeling/02-enums)）。
- **间接与行为引用类型**（按模块分工展开，此处只标坐标）：
  - **受借用检查保护的引用**：`&T` / `&mut T`（详见 [5.2 借用与切片](/rust/05-memory/02-borrowing)）；
  - **裸指针**：`*const T` / `*mut T`（见模块 9 Unsafe 与底层边界）；
  - **函数项与函数指针**：每个函数独有的零大小函数项类型，以及可退化出的 `fn(...) -> ...` 指针（详见 [8.2 闭包与迭代器](/rust/08-abstractions/02-functional)）；
  - **Trait 对象**：`dyn Trait`，放弃固定数据形状、按行为契约投影出的动态类型（详见 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。

### 类型命名与隔离：`type` 别名 vs `Newtype`

强类型拦住了 `i32` 与 `f64` 的混算，但拦不住同为 `u64` 的 `UserId` 和 `OrderId`、或同为 `f64` 的 `Meters` 和 `Seconds` 传反。Rust 在命名与隔离上提供了两种截然不同的工具：

- **`type` 类型别名（只起外号，不隔离）**：对照 `let` 给「值」起名字，`type` 用来给「类型」起名字。它纯属编译期替换，**绝不创造新类型、不提供类型隔离，也不占任何运行期内存**，唯一用途是缩短冗长签名（如标准库 `std::io::Result<T>` 本质就是 `type Result<T> = std::result::Result<T, std::io::Error>;`）。
- **`Newtype` 模式（独立新类型，零成本隔离）**：用单字段元组结构体包裹底层类型，编译期彻底视为互不兼容的新类型，运行期与底层类型内存布局完全一致、零额外开销。

```rust
// 1. type 别名：纯外号，MetersAlias 与 f64 可以任意混用
type MetersAlias = f64;
let d: MetersAlias = 10.0;
let raw: f64 = d + 5.0; // ✅ 合法

// 2. Newtype：独立类型，编译期彻底阻断单位混算
struct Meters(f64);
struct Seconds(f64);

fn calc_speed(dist: Meters, time: Seconds) -> f64 {
    dist.0 / time.0
}
// calc_speed(Seconds(2.0), Meters(10.0)); // ❌ 编译报错：类型不匹配
```

---

## 2. 按内存大小与值域看：Rust 的特殊类型边界

承接 [4.1](/rust/04-type-system/01-evolution-and-bounds) 演进第 5 阶段：Rust 拒绝 GC，要求每个函数的栈帧大小在编译期精确算死，同时要求类型系统完整覆盖控制流。把所有类型按**内存尺寸与合法值个数**排成一条连续坐标轴，就能一次性看透 Rust 最容易让人困惑的几类特殊类型：

### 2.1 大小未知：动态大小类型（DST）与 `Sized`

绝大多数类型在编译期大小固定，但有几类类型在编译期**根本不知道占多少字节**——最常见的是已在 [3.3](/rust/03-data-modeling/03-collections) 见过的字符串本体 `str`（不是 `&str`）和动态切片本体 `[T]`（不是 `&[T]`），以及后续 [8.3](/rust/08-abstractions/03-oop-dispatch) 会拆解的 `dyn Trait`。

因为单个函数的栈帧大小必须在编译期写死，DST 有一条绝对红线：**不能裸着放进栈变量或直接按值传参，必须藏在携带元数据的胖指针背后**：

```rust
// let s: str = "hello";   // ❌ 编译报错：str 大小在编译期未知，无法在栈上留槽位
let s: &str = "hello";     // ✅ &str 是 16 字节胖指针 (ptr, len)，栈大小编译期固定
let slice: &[i32] = &[1, 2, 3]; // ✅ &[i32] 同样是 16 字节胖指针 (ptr, len)
```

由此引出标准库的一个核心标记属性——**[`Sized`](https://doc.rust-lang.org/std/marker/trait.Sized.html)**：凡是编译期大小已知的类型，编译器都会自动为它标上 `Sized`；而 `str`、`[T]`、`dyn Trait` 属于非 `Sized`（即 DST）。

### 2.2 大小固定：常规 `Sized` 类型

所有标量、结构体、枚举、定长数组 `[T; N]` 与各类指针/引用（包括 `&str`、`Box<[T]>`）都是 `Sized`：编译期可直接计算出确切字节数与对齐要求，能自由放在栈上、按值移动或放进数组。

### 2.3 大小为 0：零大小类型（ZST）

如果一个类型**只有 1 个合法值**，它在内存里就不需要任何比特位来区分状态——大小为 **0 字节**，称为 **ZST（Zero-Sized Type）**：

- 单元类型 `()`（表达式无有意义返回值时的默认类型）；
- 类单元结构体（`struct Marker;`）；
- 空数组 `[T; 0]`；
- [`std::marker::PhantomData<T>`](https://doc.rust-lang.org/std/marker/struct.PhantomData.html)（占 0 字节的幽灵标记，用于在类型层关联生命周期、所有权或 Type-State 状态）。

ZST 只在编译期参与类型检查与约束，**运行期彻底蒸发**：例如 `Box::new(())` 不会向堆分配器申请内存，`Vec<()>` 永远只维护长度计数而不分配堆缓冲区，`HashMap<K, ()>`（即 `HashSet<K>` 的底层实现）也不会为值浪费任何字节。

### 2.4 连值都不存在：Never 类型 `!`

再往坐标轴的另一端走一步，是**连 1 个合法值都不存在（0 个值）**的发散类型——**Never 类型 `!`**。它用来表示**永不正常返回给调用方的表达式**，典型来源包括：`return`、`continue`、`break`、`panic!`、无 `break` 的无限 `loop` 以及 `std::process::exit`。

因为 `!` 类型的表达式永远不可能真正产出值，编译器允许 **`!` 隐式强转为任意类型**。这就直接闭环了 `match` 与 `let...else` 的类型检查规则：

```rust
for raw in ["42", "bad", "100"] {
    // 分支 1 返回 u32；分支 2 的 continue 类型是 !，可兼容为 u32
    let n: u32 = match raw.parse() {
        Ok(v) => v,
        Err(_) => continue,
    };
    println!("parsed: {n}");
}

fn parse_or_return(raw: &str) -> u32 {
    // let...else 语法强制 else 分支必须是 !（发散），确保后续 n 一定已绑定
    let Ok(n) = raw.parse::<u32>() else {
        return 0;
    };
    n
}
```

---

## 3. 按参数化看：泛型——面向编译期的「类型级函数」

前两节列出的都是**具体类型**。回到 [4.1](/rust/04-type-system/01-evolution-and-bounds) 演进第 2 阶段撞上的死结：写一个动态数组、可选包装或交换函数时，总不能为 `i32`、`f64`、`String` 各抄一份代码；但既不想退回 `void*` 丢掉类型检查，也不想给每个值贴运行时标签拖慢速度。

Rust 的解法是**泛型（Generics）**。

### 3.1 泛型的本质：类型级函数与编译期定死

在类型系统里，泛型不是运行期多态，而是**面向编译期的「类型级函数」（Type Constructor）**：

- **普通函数（运行期）**：输入值 → 输出值（如 `fn double(x: i32) -> i32`）。
- **泛型结构体 / 枚举（编译期）**：输入类型 → 输出具体类型。`Vec` 或 `Option` 本身还不是完整类型，喂给它 `i32` 后，编译期算出具体类型 `Vec<i32>` / `Option<i32>`。
- **泛型函数（编译期）**：输入类型 → 输出具体函数。喂给 `fn swap<T>` 一个 `String`，编译期产出具体函数 `swap_string`。

在 Rust 中，**所有泛型参数必须在编译期确定为具体类型**（而 [4.1](/rust/04-type-system/01-evolution-and-bounds) 讲的局部类型推导，本质上只是调用这个类型级函数时自动帮你填实参的机制）。

### 3.2 纯粹的泛型：只管「形状搬运」，不碰内部操作

注意一个极易混淆的边界：**不加任何约束的纯泛型，完全不知道 `T` 能做什么操作**。它只把 `T` 当成一个“待定形状的盒子”来存储、组合、搬运和交换：

```rust
// 1. 泛型函数：只做搬运与交换，无需知道 T 支持什么运算
fn swap_pair<T, U>(pair: (T, U)) -> (U, T) {
    (pair.1, pair.0)
}

// 2. 泛型结构体：多参数允许字段类型不同
struct Point<T, U> {
    x: T,
    y: U,
}

// 3. 泛型 impl：impl<T, U> 声明参数，Point<T, U> 使用参数
impl<T, U> Point<T, U> {
    // 方法也可声明独立于结构体的泛型参数
    fn mixup<V, W>(self, other: Point<V, W>) -> Point<T, W> {
        Point { x: self.x, y: other.y }
    }
}

// 4. 具体类型特化：只为 Point<f32, f32> 提供的方法，其他类型不可调用
impl Point<f32, f32> {
    fn distance_from_origin(&self) -> f32 {
        (self.x.powi(2) + self.y.powi(2)).sqrt()
    }
}
```

### 3.3 编译期单态化（Monomorphization）的收益与代价

Rust 在编译期间（MIR 阶段）按**实际调用到的具体类型组合**，把泛型代码复制展开为独立的具体版本——用几个生成几个，未用到的组合不会编进二进制：

```rust
// 源码
let a = Some(5i32);
let b = Some(3.14f64);
let p = swap_pair((1u8, "ok"));

// 编译期展开示意伪代码（Release 下往往进一步内联消失）
enum Option_i32 { Some(i32), None }
enum Option_f64 { Some(f64), None }
fn swap_pair_u8_str(pair: (u8, &str)) -> (&str, u8) { (pair.1, pair.0) }
```

- **收益**：无运行时类型标签、无堆装箱、无虚表间接跳转，运行期性能与手写具体类型完全等价。
- **代价**：泛型组合爆炸会拉长编译耗时并撑大二进制体积（Code Bloat；抑制膨胀的工程技巧见 [4.4 类型转换](/rust/04-type-system/04-type-conversions) 与 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。

### 3.4 闭环大小边界：隐含的 `T: Sized` 与 `?Sized` 放宽

把第 2 节的 `DST` 接回泛型，就能解开标准库文档里高频出现的 `?Sized` 语法：

因为泛型函数默认允许按值在栈上传递或存放 `T`，Rust 为**每一个泛型参数 `<T>` 都悄悄加上了默认约束 `T: Sized`**：

```rust
// 你写的泛型签名：
fn generic<T>(t: T) {}

// 编译器实际看到的签名：
fn generic<T: Sized>(t: T) {}
```

当你写一个**只通过引用或指针访问 `T`** 的通用函数或容器（例如 `Box<T>`、`Rc<T>` 或调试打印函数），希望它同时兼容 `str`、`[T]` 等 DST 时，就必须用 **`T: ?Sized`** 显式解除默认假设（读作“`T` 可以是 `Sized`，也可以不是”），并把形参放到指针/引用后面：

```rust
// 放宽约束后，可同时接收 &i32、&str（T = str）、&[u8]（T = [u8]）
fn inspect_ref<T: ?Sized>(val: &T) {
    let _ = val;
}
```

> `?Sized` 是 Rust 中**唯一**支持 `?` 放宽语法的特殊约束，它专门用来撤销编译器默认加上的 `Sized` 限制。

---

## 4. 走向类型系统的另一半

到这里，我们铺开了 Rust 类型系统的前半壁：它从**内存形状、值域与参数化复用**出发，对数据完成了第一层锚定与分类。但光知道数据长什么样还不够——

- 纯泛型只能把 `T` 当黑盒搬运，怎么在写 `max<T>` 或 `HashMap<K, V>` 时声明“传进来的类型必须能比大小或算哈希”？
- 内存布局截然不同的类型（如 4 字节栈上 `i32` 与 24 字节 `String`），如何对齐到同一套操作接口（`==`、`+`、格式化输出）？
- 全景图里一笔带过的 `dyn Trait`，背后那份“行为契约”又长什么样？

这就需要类型系统的另一半：跨过具体的内存形状，从**行为与能力契约**的维度对类型做二次锚定与分类——也就是下一篇要展开的 [4.3 Trait 行为契约](/rust/04-type-system/03-traits)。

---

## 官方文档与参考链接

- [The Rust Reference — Types](https://doc.rust-lang.org/reference/types.html)
- [The Rust Reference — Dynamically Sized Types](https://doc.rust-lang.org/reference/dynamically-sized-types.html)
- [`std::marker::Sized` 文档](https://doc.rust-lang.org/std/marker/trait.Sized.html)
- [`std::marker::PhantomData` 文档](https://doc.rust-lang.org/std/marker/struct.PhantomData.html)
