# 4.4 生命周期

> **对应原书**：Ch 10.3（Validating References with Lifetimes）

**核心结论**：生命周期标注（`'a`）**从不改变任何值的实际存活时间**，它只是写给借用检查器的**编译期约束契约**——用来声明多个引用之间存活范围的关联，让编译器在**只看函数签名、不跨函数体扫描**的前提下，100% 静态杜绝悬垂引用。

---

## 一、设计哲学：为什么必须标注，而不是全自动推导？

既然编译器能看到所有代码，为什么不自动推导出全部生命周期？答案基于两个硬性工程约束：

- **局部推理与接口稳定性**：函数签名是模块边界的稳定契约。如果编译器靠穿透函数体隐式推导，函数内部改一行实现就可能导致调用方大面积编译失败（破坏 SemVer 契约）。
- **编译速度与精准报错**：全程序流敏感分析代价极高；把约束显式写在签名里后，每个函数都能独立完成借用检查，报错精确停在违约的签名或调用点。

### 核心心智模型

- **`'a` 不是“时间长度”，而是代码中的作用域区域（Region）**：在 NLL（Non-Lexical Lifetimes）下，一个引用的生命周期精确结束于**它最后一次被使用的位置**，而非外层花括号 `}`。
- **标注只约束关系，不延长寿命**：写 `fn longest<'a>(x: &'a str, y: &'a str) -> &'a str`，不是在命令编译器“让 `x` 和 `y` 活一样久”，而是在声明——**返回值的有效范围不会超过 `x` 与 `y` 两者中较短的那个（取交集）**。
- **为什么 `'a` 总和 `&` 一起出现？** 拥有所有权的类型自己控制 `drop`，绝不会悬垂；只有借用 `&T`/`&mut T` 是指向外部内存的“借条”，才需要 `'a` 标注有效期（`struct` 签名或 `T: 'a` 里未直接见 `&`，也是内部字段藏了 `&` 传染出来的；唯一例外是循环标签 `'outer: loop`，仅复用单引号语法）。`'a` **从不插入 `drop`**，只做编译期防线校验。

---

## 二、函数、结构体与生命周期省略

### 1. 函数签名：输入与输出的关联

```rust
fn longest<'a>(x: &'a str, y: &'a str) -> &'a str {
    if x.len() > y.len() { x } else { y }
}

fn demo() {
    let s1 = String::from("long string");
    let result;
    {
        let s2 = String::from("xyz");
        result = longest(s1.as_str(), s2.as_str());
        println!("inside: {result}"); // ✅ 在 s1、s2 的交集内使用
    }
    // println!("{result}"); // ❌ E0597: s2 已销毁，交集结束
}
```

- **为什么不默认把所有入参都绑上 `'a`？** 许多入参只是用完即扔的辅助条件（如分隔符 `fn first_part<'a>(text: &'a str, sep: &str) -> &'a str` 或 `HashMap::get(&self, key: &Q)`）。若强行把无关入参也绑进 `'a`，会导致临时辅助变量销毁时误杀 `E0597`，或在返回值存活期间锁死辅助变量不准修改（`E0502`）。
- **无法凭空制造生命周期**：函数返回指向内部局部变量的引用（`fn bad<'a>() -> &'a str`）无论怎么标都会触发 `E0515`——**所有权决定析构点，借用不能反过来给数据续命**（应改为返回 `String`、`&'static str` 或 `Rc<T>`）。

### 2. 结构体与 `impl` 块标注

结构体确实与“字段本身”同生共死，但当字段是 `&T` 时，结构体只存了一张指向外部内存的借条，数据本体的生死由外部控制。把 `<'a>` 挂在结构体类型名上，是为了**跨函数边界接力传递借用约束**（否则调用方只看 `fn extract(s: &str) -> Excerpt` 无法知道返回值绑死了 `s`），并强制**结构体实例绝不能活得比 `'a` 更久**：

```rust
struct Excerpt<'a> {
    part: &'a str,
}

impl<'a> Excerpt<'a> {
    fn level(&self) -> i32 { 3 }

    // 依据省略规则三，返回值自动绑定到 &self 的生命周期
    fn announce_and_return(&self, msg: &str) -> &str {
        println!("Attention: {msg}");
        self.part
    }
}
```

#### 多生命周期参数（`<'a, 'b>`）

当结构体同时借用“长命数据”和“短命数据”时（如全局配置 + 单次请求体），共用同一个 `'a` 会把返回值压缩到较短寿命导致误杀，此时应按独立数据源拆开：

```rust
struct RequestCtx<'cfg, 'body> {
    config: &'cfg str,
    body: &'body str,
}

// 明确返回值只绑死 'cfg，body 提前销毁不受影响
fn get_config<'cfg, 'body>(ctx: &RequestCtx<'cfg, 'body>) -> &'cfg str {
    ctx.config
}
```

> 超过 2 个生命周期参数通常是设计坏味道：优先将部分字段改为拥有所有权以切断传染链。

> **工程选型边界**：除非在写零拷贝解析器、切片视图或性能敏感的热路径，业务领域结构体**优先持有所有权类型**（`String`、`Vec<T>`），避免把 `'a` 传染到整个调用链与异步状态机中。

### 3. 生命周期省略三条规则（Lifetime Elision）

绝大多数函数不需要手写 `'a`，因为编译器会按顺序套用三条确定性规则；套完后若**所有输出引用**都确定了生命周期则直接通过，否则报 `E0106`：

1. **规则一（输入独立）**：每个被省略的输入引用参数，各自获得一个独立的生命周期参数。
   - `fn f(x: &str, y: &str)` → `fn f<'a, 'b>(x: &'a str, y: &'b str)`
2. **规则二（单输入传递）**：如果**恰好只有一个**输入生命周期参数，它会被自动赋给所有输出生命周期参数。
   - `fn f(x: &str) -> &str` → `fn f<'a>(x: &'a str) -> &'a str`
3. **规则三（方法 `&self` 优先）**：如果是方法且参数列表包含 `&self` 或 `&mut self`，`self` 的生命周期会被自动赋给所有输出生命周期参数。

**规则三的常见反例**：如果方法实际返回的是**另一个参数**而非 `self` 的字段，依赖默认规则会把返回值错绑到 `self` 上导致编译报错，此时必须显式拆开：

```rust
impl<'a> Excerpt<'a> {
    fn pick_other<'b>(&self, other: &'b str) -> &'b str {
        other
    }
}
```

### 4. 泛型、Trait Bound 与 Outlives 约束合写

- **声明顺序固定**：生命周期参数在前，类型参数在后（`<'a, T>`）。
- **`'b: 'a`（Outlives）**：读作“`'b` 至少活得和 `'a` 一样久”（`'b` 覆盖 `'a`）。
- **`T: 'a`**：类型 `T` 内部包含的所有引用都至少存活 `'a`（若 `T` 不含引用，如 `String`/`i32`，则对任意 `'a` 自动成立）。

---

## 三、`T: 'static` vs `&'static T`：最高频的认知误区

两者都带着 `'static`，但语义完全不同，混淆它们是初学者卡死在多线程与泛型上的头号原因：

| 写法 | 准确含义 | 典型合法类型 |
|---|---|---|
| **`&'static T`** | **引用本身**指向的数据活在整个程序运行期 | 字符串字面量 `&'static str`、`static` 全局变量、`Box::leak` |
| **`T: 'static`** | **类型约束**：`T` 内部**不包含任何非 `'static` 的短命借用** | **`String`、`Vec<T>`、`i32`、无引用 `struct`** 以及 `&'static T` |

### 为什么 `thread::spawn` 要求 `F: 'static`？

```rust
use std::thread;

let s = String::from("owned"); // 栈上局部变量，并非全局变量
let handle = thread::spawn(move || {
    println!("{s}"); // ✅ String 满足 'static 约束！
});
handle.join().unwrap();
```

`F: 'static` **不是要求数据“永远活着”**，而是要求闭包**不能借用当前栈帧的短命引用**（因为子线程可能活得比当前函数更久）。把 `String` 通过 `move` 转移进闭包后，新线程自己拥有它、自己决定何时 `Drop`，完全满足 `T: 'static`。

> **排错铁律**：当编译器提示 `requires that ... is borrowed for 'static` 时，90% 的正确解法**不是**想办法把引用改成 `&'static`，而是**放弃借用，改传拥有所有权的 `T`（或 `Arc<T>`）**。

### 何时必须用 `&'static T`？（`-> &str` vs `-> &'static str` 与 `Box::leak` 红线）

- **`-> &str` 不是无生命周期**：它只是省略了 `'a`（绑死在入参或 `self` 上）。若函数**没有输入引用**（否则报 `E0106`），或返回字面量且**不想被入参连坐拖死**，必须显式写 `-> &'static str`。
- **四大刚需场景**：① 返回编译期常量（零分配）；② 不带 `'a` 传染的轻量元信息（错误描述、监控指标名）；③ 进程级全局只读配置跨线程共享（`static CFG: OnceLock<T>`，免 `Arc` 原子计数争用）；④ `no_std`/嵌入式无堆热路径。
- **`Box::leak` 红线**：仅可用于**进程级单例**（优先用 `OnceLock`/`LazyLock`）；**严禁对请求级/动态数据调用 `Box::leak`**，否则会永久泄漏堆内存直至 OOM。

---

## 四、进阶实战：HRTB（`for<'a>`）与型变（Variance）

### 1. 高阶 Trait 约束：HRTB（`for<'a>`）

**痛点场景**：编写高阶函数 `apply`，需要在函数内部**把局部临时数据的引用**传给外部传入的闭包 `f`：

```rust
// ❌ 错误写法：'a 由调用方选定（必然长于 apply 函数体），局部 s 无法满足 'a
// fn apply<'a, F: Fn(&'a str)>(f: F) {
//     let s = String::from("local");
//     f(&s); // E0597: `s` does not live long enough
// }

// ✅ 正确写法（HRTB）：F 必须对「任意」生命周期 'a 都成立
fn apply<F>(f: F)
where
    F: for<'a> Fn(&'a str),
{
    let s = String::from("local");
    f(&s);
}
```

- **`Fn(&str)` 默认自带 HRTB**：写 `F: Fn(&str)` 时编译器会自动脱糖为 `F: for<'a> Fn(&'a str)`，日常闭包通常无感知。
- **何时必须手写 `for<'a>`**：自定义带生命周期参数的 Trait 约束（如 `serde` 中常见的 `for<'de> Deserialize<'de>`，等价于 `DeserializeOwned`），或函数指针类型 `for<'a> fn(&'a str) -> &'a str`。

### 2. 型变（Variance）：为什么 `&mut T` 经常让生命周期报错？

**型变**回答一个直观问题：假设 `'long: 'short`（`'long` 比 `'short` 活得久），能否把 `Container<'long>` 直接当成 `Container<'short>` 使用？

- **协变（Covariant）**：允许长生命周期安全缩短为短生命周期（`&'long T` → `&'short T`）。
  - 常见类型：`&'a T`（对 `'a` 和 `T` 均协变）、`Box<T>`、`Vec<T>`、`Rc<T>`、`[T]`、`fn() -> T`。
- **不变（Invariant）**：**严禁缩短也严禁拉长**，生命周期必须完全一致。
  - 常见类型：**`&'a mut T` 对 `T` 不变**（但对 `'a` 本身协变）、`Cell<T>`、`RefCell<T>`、`UnsafeCell<T>`、`*mut T`。
- **逆变（Contravariant）**：方向相反，要求更弱（能接短生命周期）的函数可替代要求更强的函数。
  - 常见类型：`fn(T)` 对参数类型 `T` 逆变。

#### 为什么 `&'a mut T` 对 `T` 必须是不变的？

```rust
fn overwrite<'a>(slot: &mut &'a str, val: &'a str) {
    *slot = val;
}

fn demo() {
    let mut global: &'static str = "hello";
    {
        let local = String::from("short");
        // 如果 &mut T 允许协变，编译器就会把 &mut &'static str 缩短为 &mut &'short str，
        // 从而把 local 的短引用塞进 global，离开块后 global 立刻悬垂！
        // overwrite(&mut global, &local); // ❌ E0597: 被不变性精准拦截
    }
}
```

#### 实战头号陷阱：`&'a mut Foo<'a>` 永久独占借用

```rust
struct Parser<'a> {
    input: &'a str,
}

impl<'a> Parser<'a> {
    // ❌ 灾难签名：把方法借用周期和结构体内部 'a 绑死，加上 &mut 不变性，
    // 调用一次后 Parser 会被独占借用到整个 'a 结束，后续再也无法调用任何方法！
    fn bad_step(&'a mut self) {}

    // ✅ 正确签名：省略 &mut self 的生命周期，使其独立于 'a（即 &'b mut Parser<'a>）
    fn good_step(&mut self) {}
}
```

> **判断铁律**：在 `impl<'a> Type<'a>` 里，**几乎永远不要在方法参数上写 `&'a mut self`**；让 `&mut self` 使用省略的独立匿名生命周期即可。

---

## 五、高频编译报错速查

- **`E0106`（missing lifetime specifier）**：返回引用但无法套用三条省略规则 → 显式声明 `'a` 并绑定到对应的输入引用参数。
- **`E0515`（cannot return value referencing local variable）**：返回了指向栈上局部变量的引用 → 改为按值返回（Move）、返回 `&'static str` 或 `Rc<T>`/`Arc<T>`。
- **`E0597`（borrowed value does not live long enough）**：数据比持有引用的变量/结构体/守卫先销毁 → 调整变量声明顺序、缩小借用或 `RefCell` 守卫的作用域（留意表达式末尾分号），或改用所有权。
- **`E0499` / `E0502`（方法调用后对象被锁死直到作用域结束）**：检查 `impl<'a> Foo<'a>` 中是否误写了 `fn f(&'a mut self)` → 去掉 `&mut self` 上的 `'a`。
- **`E0621`（explicit lifetime required in the type of ...）**：函数体返回了某个参数引用，但签名里没给该参数标上与返回值一致的 `'a` → 补齐对应参数的 `'a` 标注或改为返回所有权。
