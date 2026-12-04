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

`Vec<T>` 在栈上占 **24 字节**（64 位平台）：`ptr`（指向堆上连续内存）、`len`（当前元素数）、`cap`（已分配容量）。`Vec::new()` 不触发任何堆分配（`cap = 0`）；当 `len == cap` 时继续 `push`，`Vec` 会按 2 倍策略申请新堆块、搬迁旧元素并释放旧内存。

这也是下面这段代码被借用检查器直接拦下的根本原因：

```rust
let mut v = vec![1, 2, 3, 4, 5];
let first = &v[0];  // 不可变借用 v
v.push(6);          // error[E0502]: 扩容可能搬走整块堆内存，导致 first 变成悬垂指针！
println!("{first}");
```

### 2. 创建、读取与遍历

```rust
let mut v = Vec::new(); // 空 Vec 若后续无 push，需显式标注 Vec<i32>
v.push(10);

let v = vec![10, 20, 30]; // vec! 宏根据元素自动推导类型

// 两种读取方式：
let a: &i32 = &v[1];           // 越界直接 panic（适合断定索引合法的场景）
let b: Option<&i32> = v.get(9); // 越界返回 None（适合外部输入索引）

// 遍历修改：循环变量为 &mut T，需解引用 *x
let mut v = vec![10, 20, 30];
for x in &mut v {
    *x += 5;
}
```

### 3. 在 `Vec` 中存放不同类型

`Vec<T>` 要求所有元素同构（连续内存需确定单元素大小）。需要存放异构数据时有两种标准做法：

- **类型集合封闭已知**（最常用、零虚表开销）：用 `enum` 包裹变体，存 `Vec<Cell>`，取出时 `match` 穷尽处理。
- **类型集合开放可扩展**：存 `Vec<Box<dyn Trait>>`（动态分发，见 `7.2 OOP 与动态分发`）。

### 4. 开发高频方法

- **容量控制**：`Vec::with_capacity(n)`（循环写入前预分配）、`v.reserve(extra)` / `v.shrink_to_fit()`、`v.clear()`（清空元素但**保留已分配容量**，供下一轮循环零分配复用）。
- **增删与原地过滤**：
  - `v.push(x)` / `v.pop()`：尾部 O(1) 增删。
  - `v.extend(iter)` / `v.extend_from_slice(&[...])`：批量追加，常优化为单次 `memcpy`。
  - `v.swap_remove(idx)`：**O(1) 删除**（用末尾元素覆盖 `idx`，不保序；对比 `v.remove(idx)` 保序但 O(n)）。
  - `v.retain(|x| *x > 0)`：**原地过滤**，零新分配（优于 `.into_iter().filter().collect()`）。
  - `v.drain(1..3)`：取出区间元素作为迭代器消费，同时原地收缩。
- **切分、排序与查找**：
  - `v.split_off(at)`：按索引一分为二返回新 `Vec`；`v.chunks(n)` / `v.windows(n)`：零拷贝分块 / 滑动窗口视图。
  - `v.sort_unstable()` / `v.sort_by_key(|x| x.id)`：不需要保持相等元素原顺序时优先用 `sort_unstable`（更快、零辅助堆分配）。
  - `v.dedup()`：去除**相邻**重复项（全量去重需先 `sort_unstable()` 再 `dedup()`）。
  - `v.binary_search(&target)`：有序切片二分查找，返回 `Result<usize, usize>`（命中索引或应插入位置）。
- **参数与瘦身**：只读函数参数一律接 **`&[T]`**（别写 `&Vec<T>`）；不再增删时用 `v.into_boxed_slice()` 转为 `Box<[T]>`，省去 8 字节 `cap` 并释放尾部余量。

### 5. `Vec` 生态常用第三方 Crate

- **`smallvec`（`SmallVec<[T; N]>`）**：小数组优化——元素数 ≤ `N` 时直接内联存在栈上（零堆分配），超过 `N` 自动溢出到堆上。
- **`tinyvec`**：纯安全代码（`#![forbid(unsafe_code)]`）实现的小数组优化，要求元素实现 `Default`。
- **`arrayvec`（`ArrayVec<T, N>`）**：严格固定上限的纯栈上可变长数组，永不堆分配，适合嵌入式或低延迟热路径。
- **`bitvec`**：按 1 bit 紧凑存储布尔标志位，比 `Vec<bool>`（每元素 1 字节）省 8 倍内存。
- **`rayon`**：把 `v.iter()` 改成 `v.par_iter()`，一行切换多线程数据并行计算。

---

## 三、`String`、`&str` 与 UTF-8 边界

### 1. `char`、`str`、`&str` 与 `String` 底层结构

- **`char`**：单个 Unicode 标量值，固定 **4 字节**（`Copy`）。
- **`str`**（核心语言类型，DST）：一段连续、合法的 UTF-8 字节本体，**编译期大小未知（`!Sized`）**，无法在栈上预留空间——因此不能直接作为变量、参数或返回值（`fn f() -> str` 直接报 `E0277`），只能藏在指针背后（`&str`、`Box<str>`、`Arc<str>`）。Rust 三大 DST 均为同一规则：`str`、`[T]`、`dyn Trait`。
- **`&str`**：不可变字符串视图，栈上 16 字节胖指针 `(ptr, len)`，不拥有数据——可指向 `.rodata` 字面量，也可借用 `String` 的全部或局部。
- **`String`**（标准库类型）：底层是对 `Vec<u8>` 的零开销封装，保证内部永远是合法 UTF-8；栈上 24 字节头 `(ptr, len, cap)`，拥有堆上字节的所有权。

### 2. 追加、扩容与拼接

```rust
let mut s = String::from("foo"); // 等价于 "foo".to_string()
s.push_str("bar");                 // 接收 &str，不拿走所有权
s.push('!');                       // 先把 4B char 编码为 1–4B UTF-8 再追加
```

- **`push_str` / `push` 底层内存路径**：`String::new()` 不分配堆内存（`cap = 0`）。追加时若 `len + added <= cap` 走 **Fast Path**（直接 `memcpy` + 更新 `len`，零分配）；否则走 **Slow Path**，按 2 倍策略（首次非零最小 8 字节）向分配器 `realloc`，可能异地搬家并释放旧堆块。由于两个合法 UTF-8 拼接必然合法，`push_str` 零编码校验开销。
- **`+` 运算符 vs `format!` 宏**：

```rust
let s1 = String::from("Hello, ");
let s2 = String::from("world!");
let s3 = s1 + &s2; // s1 被 Move 失效，s2 仍可用（&String 自动解引用转为 &str）
let s4 = format!("{s2}-{s3}"); // 推荐：不拿走任何参数的所有权，返回新 String
```

  - **`+` 为什么写成左所有权 + 右借用？** `add(mut self, other: &str)` 接管 `s1` 直接复用其堆缓冲区原地追加，避免隐式全量堆拷贝（所有权语义详见 `4.1`）。
  - **`format!` 怎么从双引号里拿到变量？** 它是编译期内置宏（非普通函数），在 AST 阶段直接扫描字面量拆出变量名 Token，展开为按引用借用 `&s2`、`&s3` 并做编译期 `Display` 校验；因此第一参数必须是字面量。

### 3. UTF-8 边界与安全切片

UTF-8 是 1–4 字节变长编码，且同一文本有**字节（`s.bytes()`）**、**Unicode 标量值（`s.chars()`）**、**字形簇（`graphemes`）**三种视角。Rust 禁止 `s[0]`，但允许按字节区间切片 `&s[a..b]`——若落点不在字符边界，运行期立刻 **panic**：

```rust
let zh = "你好"; // 6 字节（每个汉字 3 字节）
let ok = &zh[0..3]; // "你"
// let bad = &zh[0..1]; // 运行期 panic: byte index 1 is not a char boundary
```

> UTF-8 高位自同步标签、完整二进制拆解及 Rust `is_char_boundary` 的 1 条指令 O(1) 校验原理，详见 [编程通识 01：Unicode 与 UTF-8](/cs/01-unicode-and-utf8)。

### 4. 字符串选型与开发高频写法

- **类型选型**：只读参数默认用 **`&str`**（别写 `&String`）；需拥有/修改用 **`String`**；不再增删的堆字符串用 **`Box<str>`**（省 8 字节 `cap`）；大多只读偶有修改用 **`Cow<'_, str>`**（见 [3.5 类型转换](/rust/03-types-and-traits/05-type-conversions)）；路径参数用 `impl AsRef<Path>`。
- **循环拼大字符串（零多余分配）**：预分配 `String::with_capacity(n)`，配合 `push_str` 或 `std::fmt::Write` 的 `write!(&mut buf, ...)`，避免循环里反复 `format!`。
- **高频零分配切分 API**：
  - `s.split_once(':')`：拆 `key:value` 返回 `Option<(&str, &str)>`，零分配（远优于 `split().collect::<Vec<_>>()`）。
  - `s.strip_prefix("https://")` / `s.strip_suffix(".rs")`：安全去前后缀。
  - `s.trim()` / `s.lines()`（自动兼容 `\n` 与 `\r\n`）。
  - `s.char_indices()` / `s.floor_char_boundary(max_bytes)`：安全拿边界索引或按字节上限截断不 panic。
  - **`s.as_bytes() -> &[u8]`**：零拷贝把字符串视图转为原始字节切片（`ptr`/`len` 原封不动），用于网络发包、哈希计算或按字节下标扫描。
  - **`s.replace(from, to) -> String`**：只需不可变借用 `&self`，不会原地修改原串，而是在堆上分配并返回替换后的新 `String`。

### 5. 字符串生态常用第三方 Crate

- **`unicode-segmentation`**：按 Unicode 标准切分字形簇（Grapheme）与单词边界，处理含组合 Emoji 文本必备。
- **`unicode-width`**：计算字符在终端中的显示列宽（ASCII 1 列、汉字/Emoji 2 列），CLI/TUI 对齐必备。
- **`regex`**：工业级正则引擎，保证线性时间 O(n)（免疫 ReDoS 灾难回溯）。
- **`compact_str` / `smol_str`**：小字符串优化（SSO），≤ 24 字节直接内联存在栈上，零堆分配。
- **`bytes`（`Bytes` / `BytesMut`）**：引用计数的零拷贝字节切片共享，`tokio` 网络编程标配。
- **`bstr`（`BString` / `&BStr`）**：大概率是 UTF-8 但可能含非法字节的字节串（提供类 `&str` API，如 `ripgrep`）。
- **`memchr` / `aho-corasick`**：SIMD 硬件加速的单字节查找与多模式串匹配。

---

## 四、`HashMap<K, V>`：键值映射与 Entry API

`HashMap` 不在 prelude 中，需 `use std::collections::HashMap;`；底层采用 **SwissTable（`hashbrown`）** 开放寻址法 + 默认 **SipHash 1-3** 随机种子（底层控制区 SIMD 查找与 HashDoS 攻防原理详见 [编程通识 02：哈希表与 HashDoS](/cs/02-hashmap-swisstable-hashdos)）。

### 1. 创建、所有权与查询

```rust
use std::collections::HashMap;

let mut scores = HashMap::with_capacity(16); // 预分配，避免插入过程多次 2x Rehash
let team = String::from("Blue");
scores.insert(team, 10); // 非 Copy 键（String）被 Move 进 Map，team 失效

// 字面量数组直接构造（无需宏）
let preset = HashMap::from([("a", 1), ("b", 2)]);

// get 返回 Option<&V>；HashMap<String, V> 可直接传 &str 查询（靠 Borrow Trait）
let score = scores.get("Blue").copied().unwrap_or(0);
```

### 2. Entry API 组合拳与高频方法

`entry()` 通过**一次哈希查表**完成“查-插-改”，避免二次哈希与借用冲突：

- `map.entry(k).or_insert(default)`：不存在则插入 `default`（注意参数会提前求值），返回 `&mut V`。
- `map.entry(k).or_insert_with(|| expensive())`：**惰性求值**，仅键不存在时才执行闭包。
- `map.entry(k).or_default()`：不存在时插入 `V::default()`。
- `map.entry(k).and_modify(|v| *v += 1).or_insert(1)`：存在则原地修改，不存在则写入初值。
- 其他高频方法：`get_mut(&k)`、`contains_key(&k)`、`remove(&k)` / `remove_entry(&k)`、`retain(|k, v| ...)`（原地条件删除）。

### 3. `HashMap` 生态常用第三方 Crate

- **`rustc-hash`（`FxHashMap`） / `ahash` / `foldhash`**：替换默认 SipHash——100% 内部可信整数键选 `FxHashMap`，通用高速选 `ahash` / `foldhash`（外部不可信输入仍坚守默认 SipHash）。
- **`indexmap`（`IndexMap<K, V>`）**：**保持插入顺序**的哈希表，同时支持 O(1) 整数下标访问（JSON 对象、配置表极常用）。
- **`dashmap`（`DashMap<K, V>`）**：分片锁并发哈希表，高并发多线程读写时替代全局 `Arc<Mutex<HashMap>>`。
- **`lru` / `moka`**：带容量淘汰的缓存表（单线程轻量 LRU 用 `lru`，高并发带 TTL/权重淘汰用 `moka`）。
- **`phf`**：**编译期完美哈希表**——针对已知固定集合（关键字表、MIME 映射），编译期生成零碰撞表，运行期零分配。

---

## 五、标准库兄弟集合选型指南

`std::collections` 除了 `Vec` 与 `HashMap`，还有 4 个高频实用集合与 1 个慎用集合，覆盖队列、去重、有序查询与优先级调度：

### 1. `HashSet<T>`：无序去重与集合运算

- **底层**：本质就是 `HashMap<T, ()>`（值为 0 字节单元类型，无额外内存开销），要求元素实现 `Eq + Hash`。
- **核心用法**：O(1) 成员判定 `set.contains(&x)`、去重 `set.insert(x)`（返回 `bool` 表示是否首次插入），以及标准集合运算迭代器：`a.union(&b)`（并集）、`a.intersection(&b)`（交集）、`a.difference(&b)`（差集）、`a.symmetric_difference(&b)`（对称差）。

### 2. `BTreeMap<K, V>` 与 `BTreeSet<T>`：有序映射与范围查询

- **底层**：缓存友好的 **B 树**（每个节点存多组连续键值对，而非红黑树的单节点指针跳转），要求键实现 **`Ord`**（无需 `Hash`）。
- **为什么选它而不是 `HashMap`？**
  - **确定性有序遍历**：遍历结果严格按键升序，适合需要稳定输出（如生成确定性快照/配置）的场景。
  - **高效范围与极值查询**：支持 `map.range(10..=20)`、`first_key_value()` / `last_key_value()`、`pop_first()` / `pop_last()`。
  - **免疫 HashDoS**：最坏情况时间复杂度严格 O(log N)，无哈希碰撞退化风险。

### 3. `VecDeque<T>`：双端环形队列

- **底层**：基于可扩容**环形缓冲区（Ring Buffer）**，维护头尾游标 `head` / `tail`。
- **核心用法**：头尾增删均摊 **O(1)**：`push_front` / `pop_front` / `push_back` / `pop_back`。
- **避坑**：实现 FIFO 队列、BFS 广度优先搜索或滑动窗口时，**一律用 `VecDeque`**，切忌用 `Vec::remove(0)`（每次头部删除都会把后面所有元素左移一位，退化为 O(n)）。

### 4. `BinaryHeap<T>`：二叉堆（优先队列）

- **底层**：基于连续数组 `Vec<T>` 实现的**最大堆（Max-Heap）**，要求元素实现 `Ord`。
- **核心用法**：O(1) 查看最大值 `heap.peek()`，O(log N) 入队 `push` 与弹出最大值 `pop`；适合任务调度、Dijkstra 最短路、流式 Top-K 统计。
- **小顶堆写法**：标准库默认是大顶堆，需要最小堆时直接用 `std::cmp::Reverse` 包裹元素：`BinaryHeap<Reverse<i32>>`。

### 5. `LinkedList<T>`：双向链表（几乎不要用）

- 虽然标准库提供了 `LinkedList<T>`，但每个节点独立堆分配，指针跳转导致 CPU Cache 命中率极低——在绝大多数场景下，哪怕是中间插删，连续内存的 `Vec` / `VecDeque` 实测也比 `LinkedList` 快得多。只有在极少数需要 O(1) 合并两条大链表（`append`）且绝不随机访问的场景才考虑它。

---

## 六、高频编译报错与踩坑速查

- **`E0502`（持有引用期间修改 `Vec`）**：`let first = &v[0]; v.push(6);` → 先用完 `first`（或拷贝值），再执行 `push`。
- **`E0277`（字符串整数下标）**：`s[0]` 报错 → 改用 `s.bytes().nth(0)` 或 `s.chars().nth(0)`。
- **`E0382`（`+` 或 `insert` 触发 Move）**：`s1 + &s2` 后再读 `s1`，或 `map.insert(k, v)` 后再读 `k` → 拼接改用 `format!`，或按需 `.clone()`。
- **运行期 panic（越界 / 非字符边界切片）**：`v[100]` 改用 `v.get(100)`；不确定的字节区间切片改用 `s.get(0..n)` 或 `s.floor_char_boundary(n)`。
