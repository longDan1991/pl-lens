# 4.4 类型转换

> **核心结论**：承接 [4.1](/rust/04-type-system/01-evolution-and-bounds) 的强类型铁律与 [4.3](/rust/04-type-system/03-traits) 的 Trait 行为契约，Rust 拒绝隐式数值转换，但围绕标准库 Trait 与受控编译器规则构建了五层转换体系——**所有权显式转换（`From`/`TryFrom`）**、**文本互转（`Display`/`FromStr`）**、**零拷贝借用转换（`AsRef`/`Borrow`/`Cow`）**、**受控隐式强制转换（Coercion）** 与 **底层位级转换（`as`）**，把每一次转换的成本与失败风险都摊在明面上。

---

## 1. 设计哲学：按风险分层，将安全转换收归 Trait 契约

- **为什么禁止 `i32` 自动转 `i64` 或 `f64`？** 吸取 C 语言隐式转换导致静默截断、符号位翻转与精度丢失的教训，Rust 在 [4.1](/rust/04-type-system/01-evolution-and-bounds) 立下了拒绝隐式数值转换的铁律。
- **为什么把安全转换做成 Trait？** 除最底层的 `as` 逃生口外，Rust 将几乎所有安全转换都抽象为 [4.3](/rust/04-type-system/03-traits) 所讲的标准库 Trait 契约：无损转换走 `From`/`Into`，可失败转换走 `TryFrom`/`TryInto`，零拷贝视图投影走 `AsRef`/`Borrow`。这样不仅语义自明，还能直接配合泛型与覆盖实现（Blanket Impl）在生态中通用。
- **为什么又唯独放行少数隐式强制转换（Coercion）？** 像 `&String → &str`、`&mut T → &T` 这类转换只发生在引用/指针侧，属于**零拷贝视图降级**，不改变底层数据语义、不分配堆内存、绝对安全，放行它们能在守住安全底线的前提下显著提升手感。

---

## 2. 所有权级显式转换：`From` / `Into` 与 `TryFrom` / `TryInto`

### 2.1 无损转换：`From<T>` 与 `Into<U>`

**铁律：永远只实现 `From`，绝不手写 `Into`**——这正是 [4.3 覆盖实现（Blanket Impl）](/rust/04-type-system/03-traits) 最经典的落地：标准库已为所有 `U: From<T>` 批量实现了 `T: Into<U>`。配合 [4.2](/rust/04-type-system/02-types-and-generics) 的 `Newtype` 隔离，可以在零成本业务类型之间建立清晰的显式转换边界：

```rust
struct UserId(u64);

impl From<u64> for UserId {
    fn from(v: u64) -> Self { Self(v) }
}

let id1 = UserId::from(42);   // 显式指定目标类型
let id2: UserId = 42.into();  // 双向类型推导：靠左侧 : UserId 反推出 Into<UserId>
```

**`.into()` 与局部双向类型推导**：
- 若只写 `let id = 42.into();`，编译器无法确定目标类型，直接报 `E0282`。
- 工程中通常不必手写变量类型标注，靠**函数形参**或**返回值签名**即可反推：

```rust
fn load_user(id: UserId) { /* ... */ }
load_user(42.into()); // 从形参类型反推出 Into<UserId>

// 高频库 API 惯用法：接 impl Into<String>，调用方传 &str 或 String 都兼容
fn greet(name: impl Into<String>) {
    let s: String = name.into(); // 传 String 时零拷贝直接移入，传 &str 时才分配
    println!("hi {s}");
}
greet("alice");
greet(String::from("bob"));
```

### 2.2 可失败转换：`TryFrom<T>` 与 `TryInto<U>`

当转换可能越界或校验失败时（如大整数转小整数、原始值构造合法领域类型），实现 `TryFrom`（同样通过 Blanket Impl 自动获得 `TryInto`）。它的签名直接用到了 [4.3](/rust/04-type-system/03-traits) 的**关联类型 `type Error;`**——由接口留出错误占位符，实现方填入具体错误类型，返回 `Result<Self, Self::Error>`，替代静默截断的 `as`：

```rust
let big: i32 = 300;
let small: Result<u8, _> = u8::try_from(big); // Err(TryFromIntError)，安全拦下越界
let ok: u8 = 200i32.try_into().unwrap();      // Ok(200)
```

> 在后续 [8.1 错误处理与失败建模](/rust/08-abstractions/01-error-handling) 中，`?` 运算符在向上传播错误时，底层同样依赖 `From` Trait 自动完成不同错误类型之间的转换。

---

## 3. 文本与类型的互转：`ToString` 与 `FromStr`

### 3.1 任意类型 → `String`（`Display` + `ToString`）

不要直接手写 `impl ToString`，只需实现 `std::fmt::Display`，标准库通过 Blanket Impl 自动赋予 `.to_string()`。

### 3.2 `&str` → 任意类型（`FromStr` + `.parse()`）

`.parse()` 同样依赖 [4.1](/rust/04-type-system/01-evolution-and-bounds) 的双向类型推导，可通过左侧类型标注或 Turbofish `::<T>` 指定目标类型：

```rust
let n1: u32 = "42".parse().unwrap();   // 靠左侧类型标注推导
let n2 = "42".parse::<u32>().unwrap(); // 靠 Turbofish 语法指定
```

自定义类型实现 `std::str::FromStr`（同样用关联类型 `type Err` 声明解析错误）后，即可直接支持 `"127.0.0.1".parse::<IpAddr>()`。

---

## 4. 零拷贝借用转换：`AsRef<T>`、`Borrow<T>` 与 `Cow`

这一层转换**不转移所有权、不分配新堆内存**，只把现有数据低成本地投影为目标引用视图。

### 4.1 `AsRef<T>` / `AsMut<T>`：万能借用入参

最经典的用法是文件/路径或字节切片参数——调用方无论传字面量、拥有类型还是引用都能直接编过：

```rust
use std::path::Path;

// 同时兼容 "a.txt"、String、PathBuf、&Path
fn open_file(path: impl AsRef<Path>) {
    let p: &Path = path.as_ref();
    println!("{p:?}");
}
```

- **开箱即用组合**：`AsRef<Path>`（`str`/`String`/`PathBuf`）、`AsRef<str>`（`str`/`String`/`Cow<str>`/`Box<str>`）、`AsRef<[u8]>`（`str`/`String`/`Vec<u8>`/`[u8; N]`）、`AsRef<[T]>`。
- **能力边界**：仅用于 O(1) 零拷贝视图投影；需要格式化或堆分配的转换（如 `i32 → &str`）不能用 `AsRef`。
- **抑制单态化膨胀（薄壳转发）**：呼应 [4.2](/rust/04-type-system/02-types-and-generics) 提到的单态化代码膨胀——若泛型函数体很长，外层只调一次 `.as_ref()` 后立即转发给非泛型内核 `fn inner(p: &Path)`，避免按入参类型复制整份机器码。

### 4.2 `Borrow<T>`：带哈希/相等一致性的强契约

`Borrow<T>` 签名与 `AsRef<T>` 几乎相同，但多了一条语义铁律：**借用视图 `T` 的 `Hash`、`Eq`、`Ord` 行为必须与原类型完全一致**。

- **`HashMap::get` 的零分配查询**：`pub fn get<Q: ?Sized>(&self, k: &Q) -> Option<&V> where K: Borrow<Q>, Q: Hash + Eq`。调用 `map.get("Blue")` 时，`K = String`、`Q = str`（`?Sized` 放宽允许 DST，见 [4.2](/rust/04-type-system/02-types-and-generics)），命中 `String: Borrow<str>`，直接拿 `&str` 算哈希查桶，彻底避免每次查询临时分配 `String`。
- **业务 Newtype 取舍**：给 `struct UserId(String)` 实现 `Borrow<str>` 后可用 `&str` 零分配查 `HashMap<UserId, User>`；但需权衡类型隔离——一旦开放 `Borrow<str>`，`OrderId` 借出 `&str` 也能查 `users` 表。若业务要求严格隔离且调用方本就持有 `&UserId`，不实现 `Borrow<str>` 更安全。
- **选型区分**：普通函数入参宽进 → 用 **`AsRef<T>`**；集合容器查表键 → 用 **`Borrow<T>`**。

### 4.3 `Cow<'_, B>`：写时克隆（Clone-on-Write）

`std::borrow::Cow<'a, B>` 是一个二选一枚举：`Borrowed(&'a B)`（零拷贝借用）或 `Owned(<B as ToOwned>::Owned)`（需要修改时才堆分配），且实现 `Deref<Target = B>`，调用方可直接当 `&B` 使用：

```rust
use std::borrow::Cow;

// 99% 无空格输入零拷贝借用；仅 1% 需替换时才分配新 String
fn escape_spaces(s: &str) -> Cow<'_, str> {
    if !s.contains(' ') {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.replace(' ', "%20"))
    }
}
```

- **三大刚需场景**：① `String::from_utf8_lossy(&[u8]) -> Cow<'_, str>`（合法 UTF-8 零拷贝，遇非法字节才替换）；② `serde` 零拷贝反序列化（无转义字符串直接切片借用）；③ 结构体字段兼顾静态默认值与动态覆盖（`Cow<'static, str>`）。

---

## 5. Rust 仅有的几类隐式强制转换（Coercion）

前面强调 Rust 拒绝隐式转换，却唯独在赋值、传参、返回等明确知道目标类型的**强制转换点**，允许编译器自动执行以下几类安全转换——它们的共同点是**只做指针/引用视图调整，不改变底层数值、绝不隐式堆分配**：

- **`Deref` 强制转换**：类型实现 `Deref<Target = U>` 时，编译器自动沿解引用链将引用降级。例如 `&String → &str` 直接将 24 字节 `(ptr, len, cap)` 剥掉 `cap` 投影为 [4.2](/rust/04-type-system/02-types-and-generics) 讲的 16 字节 DST 胖指针 `(ptr, len)`，零拷贝零分配（`Deref` 机制详见 [5.3 智能指针](/rust/05-memory/03-smart-pointers)）。
- **定长数组转动态切片（Unsized Coercion）**：`&[T; N] → &[T]`，使 `fn sum(s: &[i32])` 可直接接收 `&[1, 2, 3]`。
- **具体类型转 Trait 对象**：`&Post → &dyn Summary`、`Box<Post> → Box<dyn Summary>`（详见 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。
- **可变性降级**：`&mut T → &T`（独占可变引用可安全降级为只读共享引用，反之禁止）。
- **弱化函数项为函数指针**：不捕获环境的闭包或普通函数可自动退化为 `fn(...) -> ...`。

---

## 6. 原始转换 `as` 与底层红线

### 6.1 `as`：绕过 Trait 契约的位级转换

`as` 脱离了 Trait 体系，仅作用于 [4.2](/rust/04-type-system/02-types-and-generics) 的原生标量位宽、无载荷 C 风格枚举及裸指针。**它从不报错，但可能静默截断或重解释比特位**，是风险最高的逃生口：

- **大整数 → 小整数**：高位直接截断（`300i32 as u8 == 44`）。
- **有符号 ↔ 无符号**：底层二进制补码原样重新解释（`-1i8 as u8 == 255`）。
- **浮点 → 整数**：向零截断小数部分，超出范围时饱和截断到目标上下界（`NaN` 转为 `0`；Rust 1.45+ 起不再是 UB）。
- **`bool` / 无载荷 `enum` → 整数**：`true as u8 == 1`，`false as u8 == 0`。

### 6.2 字节级安全转换与 `transmute` 红线

- **数值 ↔ 字节数组**：绝不要用 `unsafe` 强转指针，优先使用标准库零开销方法 `to_le_bytes()` / `to_be_bytes()` / `from_ne_bytes()` 以及 `f32::to_bits()` / `f32::from_bits()`。
- **`std::mem::transmute`**：把任意类型 A 的比特位直接重解释为等大小的类型 B，极易因对齐或非法比特模式（如把 `2u8` 转成 `bool`）触发未定义行为（UB）。日常业务几乎用不到它（详见 `9.1 Unsafe、内存边界与 FFI`）。

---

## 7. 类型转换决策速查

按**是否转移所有权、是否可能失败、是否安全**三条轴快速定型：

- **转移所有权且无损**（如 `u8 → u32`、Newtype 包装）→ 实现/调用 **`From` / `Into`**。
- **转移所有权且可能失败**（如 `i32 → u8`、带校验构造）→ 实现/调用 **`TryFrom` / `TryInto`**。
- **文本与类型互转** → **`FromStr`（`.parse()`）** / **`Display`（`.to_string()`）**。
- **不转移所有权，仅零拷贝借用视图** → 通用函数入参用 **`AsRef<T>`**，集合查表键用 **`Borrow<T>`**，读多写少按需克隆用 **`Cow`**。
- **明确需要位级截断、补码重解释或裸指针强转** → **`as`**（数值与字节数组互转优先 `to_le_bytes` / `from_bits`）。

到这里，整个模块 4「类型系统」从演进观、类型全景与泛型、Trait 行为契约到类型转换全部合龙。转换选型中反复出现的“转移所有权 vs 借用视图”，正是下一模块 [5.1 所有权与 Drop](/rust/05-memory/01-ownership) 要彻底拆解的核心命题。

---

## 官方文档与参考链接

- [`std::convert` 转换 Trait 模块](https://doc.rust-lang.org/std/convert/index.html)
- [`std::borrow` 借用与 `Cow` 模块](https://doc.rust-lang.org/std/borrow/index.html)
- [`std::ops::Deref` Trait](https://doc.rust-lang.org/std/ops/trait.Deref.html)
- [The Rust Reference — Type Coercions](https://doc.rust-lang.org/reference/type-coercions.html)
