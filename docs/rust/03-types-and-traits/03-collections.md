# 3.3 集合与字符串

> **对应原书**：Ch 8（Common Collections）

**核心结论**：标准库三大高频集合（`Vec<T>`、`String`、`HashMap<K, V>`）均把变长数据存放在**堆上**，栈上只保留定长控制头。它们的 API 设计直接体现了 Rust 的三条底线：**防悬垂指针**、**强 UTF-8 合法性**、**默认安全优先于微基准**。

---

## 一、设计哲学：把隐性代价与编码陷阱全部显式化

1. **栈头 + 堆数据**：原生数组 `[T; N]` 编译期定长且在栈上；集合在运行期可动态增删，因此数据放堆上，离开作用域时由 `Drop` 自动释放整块堆内存及其元素。
2. **拒绝“看似 O(1) 实则有歧义”的 API**：`String` 刻意禁止 `s[0]` 下标访问——在 UTF-8 变长编码下，按字节切会切碎多字节字符，按 Unicode 字符数找又是 O(n)，Rust 宁愿让你显式调用 `.bytes()` 或 `.chars()`，也不提供误导性的语法糖。
3. **默认安全优先**：`HashMap` 默认采用抗碰撞攻击的 **SipHash** 而非最快的非加密哈希，默认先防 HashDoS 漏洞，确有性能瓶颈再显式替换 Hasher。

---

## 二、`Vec<T>`：连续堆数组

### 1. 内存布局与扩容安全

`Vec<T>` 在栈上占 **24 字节**（64 位平台）：`ptr`（指向堆上连续内存）、`len`（当前元素数）、`cap`（已分配容量）。当 `len == cap` 时继续 `push`，`Vec` 会申请一块更大的新堆内存、把旧元素整体搬过去并释放旧内存。

这也是下面这段代码被借用检查器直接拦下的根本原因：

```rust
let mut v = vec![1, 2, 3, 4, 5];
let first = &v[0];  // 不可变借用 v
v.push(6);          // error[E0502]: 扩容可能搬走整块堆内存，导致 first 变成悬垂指针！
println!("{first}");
```

> **工程习惯**：如果提前知道大概元素数量，用 `Vec::with_capacity(n)` 一次性预分配，避免循环 `push` 触发多次扩容与拷贝。

### 2. 创建、读取与遍历

```rust
let mut v = Vec::new(); // 空 Vec 若后续无 push，需显式标注 Vec<i32>
v.push(10);

let v = vec![10, 20, 30]; // vec! 宏根据元素自动推导类型

// 两种读取方式：
let a: &i32 = &v[1];           // 越界直接 panic（适合断定索引合法的场景）
let b: Option<&i32> = v.get(9); // 越界返回 None（适合外部输入索引）
```

遍历修改元素时，注意循环变量是 `&mut T`，需解引用 `*x`：

```rust
let mut v = vec![10, 20, 30];
for x in &mut v {
    *x += 5;
}
```

### 3. 在 `Vec` 中存放不同类型

`Vec<T>` 要求所有元素同构（编译器必须知道每个元素在连续内存里占多少字节）。需要存放异构数据时有两种标准做法：

- **类型集合封闭已知**（最常用、零虚表开销）：用 `enum` 包裹变体，存 `Vec<Cell>`，取出时 `match` 穷尽处理。
- **类型集合开放可扩展**：存 `Vec<Box<dyn Trait>>`（动态分发，见 `7.2 OOP 与动态分发`）。

---

## 三、`String`、`&str` 与 UTF-8 边界

### 1. `String` vs `&str` 到底是什么？

- **`String`**（标准库类型）：底层就是对 `Vec<u8>` 的封装，额外保证内部字节永远是**合法 UTF-8**。栈上 24 字节头 `(ptr, len, cap)`，拥有堆上字节的所有权，可增长、可修改。
- **`&str`**（核心语言切片）：不可变字符串视图，栈上 16 字节胖指针 `(ptr, len)`，不拥有数据——可以指向编译进二进制只读段的字符串字面量，也可以借用 `String` 的全部或局部。

### 2. 创建与拼接

```rust
let mut s = String::from("foo"); // 等价于 "foo".to_string()
s.push_str("bar");                 // 接收 &str，不拿走参数所有权
s.push('!');                       // 追加单个 char
```

**`+` 运算符 vs `format!` 宏**：

```rust
let s1 = String::from("Hello, ");
let s2 = String::from("world!");
let s3 = s1 + &s2; // 注意：s1 被 Move 失效，s2 仍可用（&String 自动解引用转为 &str）
```

`+` 底层调用 `fn add(self, s: &str) -> String`：它接管 `s1` 的堆缓冲区直接往后追加 `s2` 的内容，避免多一次全量拷贝。但拼接三段以上时可读性极差，日常直接用 **`format!`**（不拿走任何参数的所有权，返回新 `String`）：

```rust
let s = format!("{s2}-{s3}");
```

### 3. 为什么禁止 `s[0]`，以及如何安全切片与遍历？

UTF-8 中英文占 1 字节、汉字通常占 3 字节、Emoji 占 4 字节。同一段字符串有三个完全不同的观察视角：

- **字节（Bytes）**：`s.bytes()` —— 底层 `u8` 序列，长度即 `s.len()`。
- **Unicode 标量值（`char`）**：`s.chars()` —— 每个元素是 4 字节 `char`。
- **字形簇（Grapheme Clusters）**：人类肉眼看到的“一个字”（如带变音符或组合 Emoji），标准库不内置，需用第三方 crate `unicode-segmentation`。

**切片陷阱**：Rust 允许范围切片 `&s[0..3]`，但偏移量按**字节**计。如果切在多字节 UTF-8 字符中间，运行期立刻 **panic**：

```rust
let zh = "你好"; // 6 字节（每个汉字 3 字节）
let ok = &zh[0..3]; // "你"
// let bad = &zh[0..1]; // 运行期 panic: byte index 1 is not a char boundary
```

### 4. 字符串类型选型速查

- **`&str`**：函数只读参数、只读视图的默认首选（同时兼容字面量与 `&String`）。
- **`String`**：需要拥有所有权、动态拼接或修改内容时使用。
- **`Box<str>`**：创建后不再增删的堆字符串，省掉 `cap` 字段（栈上从 24 字节降到 16 字节）。
- **`Cow<'_, str>`**：大多数情况只读借用、仅少数分支需要修改时按需分配（Copy-on-Write）。

---

## 四、`HashMap<K, V>`：键值映射与 Entry API

`HashMap` 不在 prelude 中，使用前需 `use std::collections::HashMap;`；遍历顺序刻意随机化。

### 1. 插入、所有权与读取

```rust
use std::collections::HashMap;

let mut scores = HashMap::new();
let team = String::from("Blue");
scores.insert(team, 10); // 非 Copy 键（String）被 Move 进 Map，team 失效

// get 返回 Option<&V>；对 Copy 值常接 .copied().unwrap_or(0)
let score = scores.get("Blue").copied().unwrap_or(0);
```

> 注意 `scores.get("Blue")` 能直接传 `&str` 查 `HashMap<String, i32>`，背后靠的是 `Borrow` Trait（详见 `3.4 泛型与 Trait`）。

### 2. Entry API：一次查表完成“查-插-改”

日常最常见的三种更新模式：

- **直接覆盖**：`map.insert(k, new_val)`，旧值被替换并返回 `Option<V>`。
- **不存在才插入**：`map.entry(k).or_insert(default)`，返回 `&mut V`。
- **基于旧值原地更新**（如词频统计）：

```rust
let text = "hello world wonderful world";
let mut counts = HashMap::new();

for word in text.split_whitespace() {
    let count = counts.entry(word).or_insert(0);
    *count += 1;
}
```

`entry()` 既避免了“先 `contains_key` 再 `insert`”的二次哈希计算，也天然绕开了手写 `if let Some` 时常见的借用冲突。

### 3. 默认 Hasher 与性能取舍

标准库 `HashMap` 默认使用 **SipHash 1-3**，抵御恶意构造哈希碰撞的 DoS 攻击。若键全部来自内部可信数据，且性能剖析（profiling）确认哈希开销成为瓶颈，可通过自定义 `BuildHasher` 替换为 `rustc-hash`（`FxHashMap`）或 `ahash`。

---

## 五、高频编译报错与踩坑速查

- **`E0502`（持有引用期间修改 `Vec`）**：`let first = &v[0]; v.push(6);` → 先用完 `first`（或拷贝值），再执行 `push`。
- **`E0277`（字符串整数下标）**：`s[0]` 报错 → 改用 `s.bytes().nth(0)` 或 `s.chars().nth(0)`。
- **`E0382`（`+` 或 `insert` 触发 Move）**：`s1 + &s2` 后再读 `s1`，或 `map.insert(k, v)` 后再读 `k` → 拼接改用 `format!`，或按需 `.clone()`。
- **运行期 panic（越界 / 非字符边界切片）**：`v[100]` 改用 `v.get(100)`；不确定的字节区间切片改用 `s.get(0..n)` 返回 `Option<&str>`。
