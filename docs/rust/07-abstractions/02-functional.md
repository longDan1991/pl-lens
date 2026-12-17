# 7.2 闭包与迭代器

> **核心结论**：Rust 的闭包与迭代器不是为了“写起来像函数式”，而是要在**无 GC、无隐式堆分配**的前提下，同时拿下函数式的声明式表达力与过程式的机器码性能。闭包在编译期脱糖为栈上匿名结构体，迭代器链拼装为嵌套泛型状态机，再交由单态化与编译器优化将抽象打平。

---

## 1. 演进视角：函数式合流与两道系统级死结

### 1.1 为什么要函数式表达？

命令式 `for` 循环把三件正交的事硬揉在同一个代码块里：**遍历推进**（索引、边界）、**控制流**（`break`/`continue`、标志位）和**业务计算**（过滤、变换、归约）。代码一复杂，三个硬伤立刻暴露：

- **可变中间状态多**：先声明半初始化的 `mut` 容器再往里塞，索引越界、漏重置状态全是高频 Bug 源。
- **无法组合**：两段循环逻辑想拼起来，要么复制粘贴揉进同一个 `for`，要么先吐一个中间数组再跑下一趟。
- **隐含顺序依赖**：循环体可能读写外部可变状态，编译器和运行时不敢随便并行或向量化。

函数式表达的解法很直接：**把「控制流骨架」与「逐元素行为」拆开**——怎么遍历、何时短路交给标准算子，业务代码只描述“单个元素怎么算”。

### 1.2 两条脉络的合流

历史上，支撑这套写法的其实是两条原本独立的脉络：

- **命令式游标派**（1974 CLU → 1994 GoF / C++ STL）：用统一游标封装底层数据结构，把 $M$ 种容器和 $N$ 种算法解耦为 $M + N$。
- **函数式组合子派**（Lisp → ML → Haskell）：用 `map` / `filter` / `fold` 消除显式循环，但早期要么急切分配中间集合，要么层层前缀嵌套（`reduce(h, map(g, filter(f, xs)))`）难以阅读。

2005–2015 年，工业界（C# LINQ、Java 8 Stream、Python、Rust）完成了合流：**以命令式的「惰性游标」作底盘，把函数式组合子挂成流式操作，再用「一等闭包」把逐元素逻辑塞进每个算子。**

一次解决三个问题：容器与算法解耦、不再分配中间容器、把嵌套调用拉直成从左到右的流水线。

### 1.3 系统语言撞上的两道墙

带 GC 的语言靠自动堆分配和运行时机制，轻松拿下了这套流水线；但 Rust 拒绝隐式堆分配和额外运行时开销，立刻撞上两道现实难题：

1. **闭包侧**：闭包引用了外层的局部变量，一旦外层函数返回、栈帧销毁，这些变量去哪找？不靠 GC 兜底，怎么做到既不额外分配堆内存，又不会踩到悬垂引用？
2. **迭代器侧**：既想保留从左到右的 `.` 链式写法、允许第三方扩展新算子，又不能每链一步就产生中间容器或层层调用开销——抽象和性能怎么兼得？

下文顺着这两道墙逐一拆解。

---

## 2. 破局 Funarg Problem（上）：闭包的匿名结构体脱糖

### 2.1 一句话看懂 Funarg Problem

把函数作为参数或返回值传递时（即经典的 *Funarg Problem*），真正棘手的情况只有一种：

- **好办的情况**：外层函数还没返回、栈帧还活着（比如把闭包同步传给 `sort` 或 `map`），直接把局部变量的地址传进去即可。
- **真正的死结**：**外层栈帧已经销毁了，闭包还要被调用**。典型有三种现场：
  1. 函数把闭包作为返回值 `return` 出去；
  2. 把闭包丢给新线程（`std::thread::spawn`）；
  3. 把闭包存进回调队列或异步任务（`tokio::spawn`），等以后再触发。

历史上系统级与托管语言分出了三条路：GC 语言把被捕获变量统一搬到堆上由 GC 兜底；C++11 把闭包脱糖为栈上结构体，但引用捕获逃出栈帧时直接踩悬垂指针（UB）；**Rust 同样脱糖为栈上匿名结构体，但用借用检查器直接拦死悬垂引用，并用 `move` 把变量所有权搬进结构体本身。**

### 2.2 三层拆解：闭包的编译器脱糖

**第 1 层：业务代码**

```rust
let base = 10;
let mut count = 0;

let mut add_and_count = |x: i32| -> i32 {
    count += 1;
    x + base
};

let r = add_and_count(5); // r == 15, count == 1
```

**第 2 层：编译器脱糖后的完整伪代码**

编译器会为**每一个闭包表达式**生成一个全局唯一的匿名结构体，并按闭包体对外部变量的实际使用方式生成字段和调用 Trait 实现：

```rust
// 编译器生成的唯一匿名类型（不可显式写出其类型名）
struct __Closure_1<'a, 'b> {
    base: &'a i32,      // 只读 → 不可变借用
    count: &'b mut i32, // 修改 → 可变借用
}

// 所有闭包必实现 FnOnce；未消耗捕获字段 → 额外实现 FnMut
impl<'a, 'b> FnOnce<(i32,)> for __Closure_1<'a, 'b> {
    type Output = i32;
    fn call_once(mut self, (x,): (i32,)) -> i32 {
        self.call_mut((x,))
    }
}

impl<'a, 'b> FnMut<(i32,)> for __Closure_1<'a, 'b> {
    fn call_mut(&mut self, (x,): (i32,)) -> i32 {
        *self.count += 1;
        x + *self.base
    }
}
// 未实现 Fn：调用需要 &mut self 修改 *self.count
```

**第 3 层：栈上内存布局**

- `add_and_count` 在栈上就是两个指针（64 位平台占 16 字节：`&base` + `&mut count`），**零堆分配**。
- 若闭包不捕获任何外部变量（如 `|x: i32| x + 1`），匿名结构体为空结构体 `struct __Closure_2;`，**大小 0 字节（ZST）**。

### 2.3 由脱糖模型自然推出的三条规则

1. **最小权限捕获**：编译器扫描闭包体，按 **`&T` → `&mut T` → `T`（移走所有权）** 从低到高选择能通过编译的最小权限。
2. **Rust 2021+ 精准字段捕获（Disjoint Capture）**：闭包体只读 `user.name` 时，匿名结构体只存 `&user.name` 而非整个 `&user`，外部可以同时可变借用 `user.age`。边界情况是 `user` 实现了 `Drop` 且闭包需要按值移走字段时，不能拆开部分 move，仍会整结构体捕获。
3. **签名相同的两个闭包类型不相等**：`let f = |x: i32| x + 1;` 与 `let g = |x: i32| x + 2;` 脱糖为两个完全不同的匿名结构体 `__Closure_1` 与 `__Closure_2`，因此不能直接放进同一个 `Vec` 或同一个 `if/else` 返回分支。

---

## 3. 破局 Funarg Problem（下）：`move`、`Fn` 三兄弟与函数指针

### 3.1 `move` 如何解决外层栈帧销毁

当闭包需要活得比当前栈帧更久时，不写 `move` 会直接被借用检查器拦死：

```rust
fn make_adder(base: i32) -> impl Fn(i32) -> i32 {
    // 默认最小权限捕获，脱糖为 struct __Closure<'a> { base: &'a i32 }
    // base 位于 make_adder 栈帧上，函数返回即销毁
    // ❌ 编译错误：closure may outlive the current function, but it borrows `base`
    |x| x + base
}
```

加上 `move` 后，编译器把被捕获变量的**所有权（`T`）**直接搬进匿名结构体字段，不再存指向旧栈帧的引用：

```rust
fn make_adder(base: i32) -> impl Fn(i32) -> i32 {
    // 脱糖为 struct __Closure { base: i32 }
    move |x| x + base
}

fn spawn_logger(msg: String) {
    // 脱糖为 struct __Closure { msg: String }，随闭包移交新线程
    std::thread::spawn(move || {
        println!("{msg}");
    });
}
```

整个过程没有像 GC 语言那样在堆上额外分配环境对象：闭包连同其字段按值返回或移交给新线程。

### 3.2 `move` 与 `Fn` / `FnMut` / `FnOnce` 的正交性

很多人误以为写了 `move` 闭包就只能调用一次（变成 `FnOnce`）。回到脱糖模型就能看清两者的分工完全正交：

- **`move` 决定「变量怎么进结构体」**：强制按值 `T` 捕获，而不是 `&T` / `&mut T`。
- **`Fn` / `FnMut` / `FnOnce` 决定「调用时怎么用字段」**：对应调用方法接收 `&self` / `&mut self` / `self`。三者构成继承链 `Fn: FnMut: FnOnce`（详见官方文档 [`std::ops::Fn`](https://doc.rust-lang.org/std/ops/trait.Fn.html)）：
  - **`FnOnce`（`self`）**：消费自身，闭包体移出或 `drop` 了捕获字段，至少可调用 1 次（通常仅 1 次）。
  - **`FnMut`（`&mut self`）**：可变借用自身，闭包体修改了捕获字段但未消耗，可多次调用（绑定需为 `mut`）。
  - **`Fn`（`&self`）**：不可变借用自身，闭包体只读捕获字段或不捕获，可多次且并发安全地调用。

两个经典反例彻底破除混淆：

```rust
// 反例 1：写了 move，依然实现 Fn（按值搬入，但调用体只读 &self.s）
let s = String::from("hello");
let f = move || println!("{s}");
f();
f(); // 正常反复调用

// 反例 2：没写 move，却只能实现 FnOnce（调用体消耗了 s）
let s = String::from("hello");
let g = || drop(s);
g();
// g(); // ❌ 编译错误：use of moved value: `g`
```

**自动 Trait 传导**：既然闭包本质是普通结构体，它是否实现 `Copy` / `Clone` / `Send` / `Sync`，完全由捕获字段决定（例如只捕获 `i32` 则自动 `Copy + Send + Sync`；捕获了 `Rc<T>` 则不是 `Send`）。

### 3.3 函数项、函数指针与返回闭包

唯一匿名结构体带来了一个签名问题：高阶函数该如何接收和返回闭包？先分清两种容易混淆的 `fn`：

```rust
fn add_one(x: i32) -> i32 { x + 1 }

// 1. 函数项（fn item）：每个具名函数是独立的零大小类型（0 字节），编译期静态分发
let f_item = add_one;

// 2. 函数指针（fn pointer）：占 1 个指针（8 字节），运行期间接调用，自动实现 Fn + FnMut + FnOnce
let f_ptr: fn(i32) -> i32 = add_one;

// 3. 无捕获闭包可隐式强转为函数指针（常用于对接 C FFI 回调，见 8.1）
let c_ptr: fn(i32) -> i32 = |x| x + 1;
```

- **接收回调的三种选型**：
  - `f: impl Fn(i32) -> i32`（或泛型 `<F: Fn(i32) -> i32>`）：**默认首选**，静态单态化可内联，同时兼容闭包和普通函数。
  - `f: fn(i32) -> i32`：明确禁止捕获状态，或需要把回调交给 C FFI。
  - `f: &dyn Fn(i32) -> i32`：动态分发，用于异构集合或主动抑制单态化膨胀。
- **返回闭包（为何不能裸写 `-> Fn(...)`）**：`Fn` 是 Trait 而非具体类型，编译器不知道返回值占多少字节，必须二选一：
  - **单一返回路径**：返回 `impl Fn(...) -> ...`，隐藏唯一匿名类型，调用方仍按具体大小放栈上，零堆开销。
  - **多分支返回不同闭包**：两个分支是不同匿名结构体，必须装箱抹平类型，返回 `Box<dyn Fn(...) -> ...>`：

```rust
fn make_op(add: bool, k: i32) -> Box<dyn Fn(i32) -> i32> {
    if add {
        Box::new(move |x| x + k)
    } else {
        Box::new(move |x| x * k)
    }
}
```

> 这里第一次被迫用 `Box<dyn Trait>` 抹平编译期不同类型，它的底层布局与代价将在 `7.3 动态分发与多态设计` 展开。

---

## 4. 破局链式与扩展之争：`Iterator` 与 `IntoIterator` 协议

### 4.1 最小协议、闭合代数与零污染扩展

Rust 标准库 [`std::iter::Iterator`](https://doc.rust-lang.org/std/iter/trait.Iterator.html) 只强制要求实现两项，其余 70+ 个组合子全部以默认方法提供：

```rust
pub trait Iterator {
    type Item; // 关联类型：唯一确定元素类型（7.4 详述为何不用泛型）
    fn next(&mut self) -> Option<Self::Item>;

    // 70+ 默认方法：map / filter / flat_map / fold / collect ...
}
```

这套协议一次解掉了第 1 节埋下的三道历史难题：

1. **容器与算法解耦**：`Vec`、切片、`HashMap`、`mpsc::Receiver`、文件按行读取，只要实现 `next()`，立刻免费获得全部 70+ 算子。
2. **闭合链式调用**：每个适配器吃进 `Self`，返回包裹了 `Self` 的新结构体（如 `Map<Self, F>`），新结构体依然实现 `Iterator`，天然支持从左到右 `.` 到底，摆脱前缀嵌套。
3. **开放且零污染的第三方扩展**：生态库（如 [`itertools`](https://docs.rs/itertools)）不必修改标准库，只需定义扩展 Trait 并对所有 `Iterator` 做 blanket impl：

```rust
pub trait Itertools: Iterator {
    fn unique(self) -> Unique<Self> where Self: Sized { /* ... */ }
}
impl<T: ?Sized + Iterator> Itertools for T {}
```

调用方 `use itertools::Itertools;` 后即可直接 `.filter(...).unique().map(...)` 无缝接入，无包装对象开销、无全局污染。

### 4.2 `IntoIterator`、`for` 脱糖与三态迭代

容器本身不是迭代器，遍历需要独立的游标状态。`for` 循环的桥梁是 [`IntoIterator`](https://doc.rust-lang.org/std/iter/trait.IntoIterator.html)：

```rust
// 业务代码
for item in collection {
    process(item);
}

// 编译器脱糖
let mut iter = IntoIterator::into_iter(collection);
while let Some(item) = iter.next() {
    process(item);
}
```

对应所有权三态，标准集合对 `&C`、`&mut C`、`C` 分别实现了 `IntoIterator`：

- `xs.iter()` / `for x in &xs`：产出 `&T`，只读借用，循环后 `xs` 仍可用。
- `xs.iter_mut()` / `for x in &mut xs`：产出 `&mut T`，原地修改元素。
- `xs.into_iter()` / `for x in xs`：产出 `T`，消费原集合，元素所有权移出。

### 4.3 适配器 vs 消费者：数据依赖边界

迭代器方法严格分为两类，区分依据不是人为约定，而是**计算模型上的数据依赖边界——能否用 $O(1)$ 栈上局部状态增量吐出下一个元素**：

- **适配器（Adapter，`Iterator -> Iterator`）**：`map`、`filter`、`flat_map`、`filter_map`、`zip`、`enumerate`、`take`、`skip`、`chain`、`peekable`。
  - 内部**不调用 `next()`**，只在栈上把上游迭代器与闭包打包进新结构体（构造状态机蓝图）。标准库为所有适配器标注了 `#[must_use]`，只拼管道不消费会直接告警。
- **消费者（Consumer，`Iterator -> Value`）**：`collect`、`fold`、`reduce`、`sum`、`count`、`max`、`find`、`any`、`all`、`for_each`。
  - 内部驱动 `while let Some(x) = self.next()` 循环，是整条管道唯一的“点火器”。凡是需要**全局视野**（如 `sum`/`max`/`collect`）或产出**标量/副作用**（如 `find`/`for_each`）的操作，都属于消费者。

这种拆分不仅消灭了中间容器，还天然支持**无限流与短路求值**——`(0..).filter(is_prime).take(5).collect()` 拿到 5 个元素即刻停机。

用这条判据反看三个标准库边界设计，一切都非常自洽：

- **为什么 `Iterator` 没有 `.sort()` 适配器？** 排序是强全局依赖，不看到最后一个元素连最小值都定不下来，必然需要把整条流读进堆内存；Rust 强迫你显式 `.collect::<Vec<_>>()` 再 `.sort()`，不隐藏堆分配。
- **为什么 `.rev()` 不在基础 `Iterator` 上？** 单向流（如网络流、生成器）无法增量倒序；只有底层支持从尾部 $O(1)$ 取值的类型实现 `DoubleEndedIterator` 后，才解锁 `.rev()`。
- **为什么去重 `unique` 在 `itertools` 而不在标准库 `Iterator`？** 增量去重必须在内部维护不断膨胀的 `HashSet`，带有隐式堆分配与无界内存增长，越过了标准库适配器零隐式分配的红线。

### 4.4 衔接 7.1：`Result` 短路收集与工程高频用法

在管道中调用可能失败的解析逻辑时，不必退回手写 `for` + `match`。标准库为 `Result<C, E>` 实现了 `FromIterator<Result<T, E>>`：

```rust
let inputs = ["10", "20", "bad", "30"];

// 遇到 "bad" 立即短路停机，"30" 不会被解析，直接返回 Err(ParseIntError)
let nums: Result<Vec<i32>, _> = inputs
    .iter()
    .map(|s| s.parse::<i32>())
    .collect();
```

- **累加或遍历中短路传错**：使用 `try_fold` / `try_for_each`（闭包返回 `Result` / `Option`，可直接用 `?`）。
- **只保留成功项、丢弃失败项**：使用 `.filter_map(|s| s.parse::<i32>().ok())`。
- **`collect` 类型推导与 Turbofish**：`collect` 目标容器泛型化（支持 `Vec`、`HashSet`、`HashMap`、`String`、`Result`），左侧未标类型时用 Turbofish 指定：`iter.collect::<Vec<_>>()`。
- **迭代中修改原集合的借用冲突**：`for x in &xs` 期间 `xs` 处于不可变借用中，循环体内不能 `push`/`remove`。按条件原地删除用 `xs.retain(|x| ...)`；边遍历边移出元素用 `xs.drain(..)`。
- **常用派生 Trait 与无容器造流**：
  - `DoubleEndedIterator`（支持 `.rev()`）、`ExactSizeIterator`（精确长度，便于 `collect` 预分配）、`FusedIterator`（吐出一次 `None` 后保证永不再产出 `Some`）。
  - 简单有状态流不必手写 `struct + impl Iterator`，直接用 [`std::iter::from_fn`](https://doc.rust-lang.org/std/iter/fn.from_fn.html) 或 [`std::iter::successors`](https://doc.rust-lang.org/std/iter/fn.successors.html)。

---

## 5. 零成本抽象的真相与边界

### 5.1 为什么常与手写循环持平甚至更快

写下 `xs.iter().filter(f).map(g).sum()` 时，整条链路在编译期呈现为完全透明的嵌套静态类型 `Map<Filter<std::slice::Iter<'_, i32>, ClosureF>, ClosureG>`：

- **无动态分发**：每一层 `next()` 与闭包体在单态化后都是唯一确定的静态函数地址，无虚表跳转。
- **内联打平**：Release 模式下，LLVM 将多层 `next()` 内联融合成单趟扁平循环，栈上嵌套结构体拆散为寄存器（标量替换），全程无中间数组落地。
- **消除越界检查（BCE）**：手写 `for i in 0..slice.len() { sum += slice[i]; }` 隐含每次下标的 `i < len` 检查，循环体稍复杂就无法消除并阻断 SIMD 向量化；`slice.iter()` 内部直接用首尾指针 `(ptr, end)` 步进，天生无越界分支，更容易触发循环展开与自动向量化。

### 5.2 什么情况下“不零成本”

零成本抽象并非无条件成立，工程上有四条明确红线：

1. **Debug 模式无内联**：默认 `cargo run`（`opt-level = 0`）不会内联，8 层迭代器链就是实打实的 8 层函数调用栈，明显慢于手写循环；性能结论只在 `--release` 下有效。
2. **外部迭代遇复杂适配器不如内部迭代**：`for x in a.iter().chain(b.iter())` 每次拉取都要从最外层 `Chain::next()` 重进状态机，逐元素判断当前处于 `a` 还是 `b`；改用内部迭代（`for_each` / `fold` / `try_fold`），控制权交给 `Chain` 重写过的 `try_fold`，会先跑完 `a` 的紧致内循环再跑 `b`，消除逐元素分支（`FlatMap` 同理）。
3. **`collect()` 预分配失效**：`Vec::from_iter` 依赖 `Iterator::size_hint()` 一次性 `with_capacity`。链路中一旦经过 `filter` 或 `flat_map`，精确下界退化为 `0`，`collect()` 退化为多次扩容拷贝。已知大致规模的热路径应手动 `let mut out = Vec::with_capacity(n); out.extend(iter);`。
4. **单态化膨胀的编译期与二进制代价**：零运行时开销是用编译期为每组具体类型复制一份机器码换来的。大量不同的闭包与迭代器组合会拉长编译时间、撑大二进制体积（极端情况挤占 CPU 指令缓存）。非热路径或需要异构集合时，应主动权衡静态分发与动态分发——这也正是下一篇 `7.3 动态分发与多态设计` 的核心主题。
