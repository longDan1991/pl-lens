# 3.5 类型转换

> **收束篇**：串联 Ch 3（`as`）、Ch 8（借用视图）、Ch 10（`From`/`Into`/`AsRef`）与 Ch 15（`Deref` 强制转换），建立 Rust 类型转换全景地图。

**核心结论**：Rust 严禁隐式数值转换，但围绕 Trait 与编译器规则构建了五层层次分明的转换体系——**所有权显式转换（`From`/`TryFrom`）**、**文本互转（`Display`/`FromStr`）**、**零拷贝借用转换（`AsRef`/`Borrow`）**、**受控隐式强制转换（Coercion）** 与 **原始截断转换（`as`）**。

---

## 一、设计哲学：严禁隐式数值转换，只放行无损结构强制

- **为什么禁止 `i32` 自动转 `i64` 或 `f64`？** 隐式数值提升常伴随符号位反转、精度丢失或意外溢出；Rust 宁可让你多敲几个字符，也要把每一次可能丢失信息的转换暴露在源码里。
- **为什么又保留少数隐式强制转换（Coercion）？** 像 `&String → &str`、`&mut T → &T` 这类转换只涉及**指针视图降级或解引用**，不改变底层数值、不分配堆内存、绝对安全，放行它们能大幅提升工程手感。

---

## 二、所有权级显式转换：`From` / `Into` 与 `TryFrom` / `TryInto`

### 1. 无损转换：`From<T>` 与 `Into<U>`

**铁律：永远只实现 `From`，绝不手写 `Into`**——标准库通过 [3.4 覆盖实现（Blanket Impl）](/rust/03-types-and-traits/04-generics-traits#五、覆盖实现-blanket-implementation) 自动为所有 `U: From<T>` 生成 `T: Into<U>`。

```rust
struct UserId(u64);

impl From<u64> for UserId {
    fn from(v: u64) -> Self { Self(v) }
}

let id1 = UserId::from(42);   // 显式指定目标类型
let id2: UserId = 42.into();  // 双向类型推导：靠左侧 : UserId 反推出 Into<UserId>
```

**`.into()` 的核心机制（双向类型推导）**：
- 如果只写 `let id = 42.into();`，编译器因无法确定目标类型直接报 `E0282`。
- 在工程中通常不必手写 `: UserId`，靠**函数形参**或**返回值签名**即可完成反推：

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

### 2. 可能失败的转换：`TryFrom<T>` 与 `TryInto<U>`

当转换可能越界或校验失败时（如大整数转小整数、原始值转合法领域类型），实现 `TryFrom`（同样通过 Blanket Impl 自动获得 `TryInto`），返回 `Result<Self, Self::Error>`，替代静默截断的 `as`：

```rust
let big: i32 = 300;
let small: Result<u8, _> = u8::try_from(big); // Err(TryFromIntError)，安全拦下越界
let ok: u8 = 200i32.try_into().unwrap();      // Ok(200)
```

---

## 三、文本与类型的互转：`ToString` 与 `FromStr`

### 1. 任意类型 → `String`（`Display` + `ToString`）

不要直接手写 `impl ToString`，只需实现 `std::fmt::Display`，标准库通过 Blanket Impl 自动提供 `.to_string()`。

### 2. `&str` → 任意类型（`FromStr` + `.parse()`）

`.parse()` 与 `.into()` 共享同一套**双向类型推导**机制，可以通过左侧类型标注或 Turbofish `::<T>` 指定目标类型：

```rust
let n1: u32 = "42".parse().unwrap();   // 靠左侧类型标注推导
let n2 = "42".parse::<u32>().unwrap(); // 靠 Turbofish 语法指定
```

自定义类型实现 `std::str::FromStr` 后，即可直接支持 `"127.0.0.1".parse::<IpAddr>()` 这种地道写法。

---

## 四、零拷贝借用转换：`AsRef<T>` 与 `Borrow<T>`

这一层转换**不转移所有权、不分配新堆内存**，只把现有数据低成本地投影为目标引用视图。

### 1. `AsRef<T>` / `AsMut<T>`：万能借用入参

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
- **防单态化膨胀（薄壳转发模式）**：若泛型函数体很长，外层泛型只调用一次 `.as_ref()` 后立即转发给内部非泛型 `fn inner(p: &Path)`，避免为每种入参类型复制整份机器码。

### 2. `Borrow<T>`：带哈希/相等一致性的强契约

`Borrow<T>` 签名看起来和 `AsRef<T>` 几乎一样，但多了一条语义铁律：**借用视图 `T` 的 `Hash`、`Eq`、`Ord` 行为必须与原类型完全一致**。

- **`HashMap::get` 的三步零分配推导**：`pub fn get<Q: ?Sized>(&self, k: &Q) -> Option<&V> where K: Borrow<Q>, Q: Hash + Eq`。调用 `map.get("Blue")` 时，`K = String`、`Q = str`，命中标准库 `String: Borrow<str>`，直接拿 `&str` 算哈希找桶并比较——彻底避免每次查表临时分配 `String`。
- **业务 Newtype 实战与取舍**：给 `struct UserId(String)` 实现 `Borrow<str>` 后，即可直接用 `&str` 零分配查询 `HashMap<UserId, User>`。若项目中有大量强类型 ID，可用 10 行 `macro_rules!` 批量生成 `Borrow<str>`/`AsRef<str>` 消除样板代码；但需权衡——实现 `Borrow<str>` 后，`OrderId` 转成 `&str` 也能查 `users` 表，若业务要求严格类型隔离且调用方本就持有 `&UserId`，直接不实现 `Borrow<str>` 更安全。
- **选型区分**：普通函数入参宽进 → 用 **`AsRef<T>`**；集合容器查表键 → 用 **`Borrow<T>`**。

### 3. `Cow<'_, B>`：写时克隆（Clone-on-Write）

`std::borrow::Cow<'a, B>` 是一个二选一枚举：`Borrowed(&'a B)`（零拷贝借用）或 `Owned(<B as ToOwned>::Owned)`（需要修改时才堆分配），且实现 `Deref<Target = B>`，调用方可直接当 `&B` 使用（`'_` 为匿名生命周期占位符）。

```rust
use std::borrow::Cow;

// 99% 无空格输入零拷贝借用；仅 1% 需替换时才分配新 String（返回 &str 会撞局部悬垂 E0515）
fn escape_spaces(s: &str) -> Cow<'_, str> {
    if !s.contains(' ') {
        Cow::Borrowed(s)
    } else {
        Cow::Owned(s.replace(' ', "%20"))
    }
}
```

- **三大刚需场景**：① `String::from_utf8_lossy(&[u8]) -> Cow<'_, str>`（合法 UTF-8 零拷贝，遇非法字节才替换）；② `serde` 零拷贝解析（无转义字符串直接切片借用）；③ 结构体字段兼顾静态默认值与动态覆盖（`Cow<'static, str>`）。

---

## 五、Rust 仅有的几类隐式强制转换（Coercion）

在赋值、传参、返回等明确知道目标类型的位置，编译器会自动执行以下几类安全的隐式转换：

- **`Deref` 强制转换**：类型实现 `Deref<Target = U>` 时，在明确知道目标类型的**强制转换点**（函数实参、显式类型绑定、返回值、结构体字段）自动链式转换。例如 `&String → &str` 直接将 24B `(ptr, len, cap)` 剥掉 `cap` 投影为 16B `(ptr, len)`，零拷贝零分配（详见 [4.3 智能指针](/rust/04-memory/03-smart-pointers)）。
- **定长数组转动态切片（Unsized Coercion）**：`&[T; N] → &[T]`，因此 `fn sum(s: &[i32])` 可以直接接 `&[1, 2, 3]`。
- **具体类型转 Trait 对象**：`&Post → &dyn Summary`、`Box<Post> → Box<dyn Summary>`。
- **可变性降级**：`&mut T → &T`（独占可变引用可安全降级为只读共享引用，反之绝对不行）。
- **弱化函数项为函数指针**：不捕获环境的闭包或普通函数可自动转为 `fn(...) -> ...`。

---

## 六、原始转换 `as` 与底层红线

### 1. `as` 到底做了什么？

`as` 只适用于原生标量类型、无载荷 C 风格枚举及裸指针之间的底层转换，**它从不报错，但可能静默丢失信息**：

- **大整数 → 小整数**：高位直接截断（`300i32 as u8 == 44`）。
- **有符号 ↔ 无符号**：底层二进制补码原样重新解释（`-1i8 as u8 == 255`）。
- **浮点 → 整数**：向零截断小数部分，超出范围时饱和截断到目标类型上下界（`NaN` 转为 `0`；Rust 1.45+ 起不再是 UB）。
- **`bool` / 无载荷 `enum` → 整数**：`true as u8 == 1`，`false as u8 == 0`。

### 2. 字节级安全转换与 `transmute` 红线

- **数值 ↔ 字节数组**：绝不要用 `unsafe` 强转指针，标准库已提供零开销的 `to_le_bytes()` / `to_be_bytes()` / `from_ne_bytes()` 及 `f32::to_bits()` / `f32::from_bits()`。
- **`std::mem::transmute`**：把任意类型 A 的比特位直接重解释为等大小的类型 B，极易因对齐、非法比特模式（如把 `2u8` 转成 `bool`）触发未定义行为（UB）。日常业务几乎永远用不到它（详见 `7.4 Unsafe 与 FFI`）。

---

## 七、类型转换决策速查

- **无损转换（如 `u8 → u32`、自定义类型包装）** → 实现/调用 **`From` / `Into`**。
- **可能越界或失败（如 `i32 → u8`、校验构造）** → 实现/调用 **`TryFrom` / `TryInto`**。
- **字符串解析或转字符串** → **`FromStr`（`.parse()`）** / **`Display`（`.to_string()`）**。
- **零拷贝借用入参（兼容 `&str`/`String`/`PathBuf`）** → **`AsRef<T>`**（集合查找用 **`Borrow<T>`**）。
- **确需截断/补码重解释/裸指针转换** → **`as`**（若要数值与字节数组互转，优先 `to_le_bytes` / `from_bits`）。
