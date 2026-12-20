# 7.3 OOP 与动态分发

> **核心结论**：面向对象（OOP）真正不可替代的价值，是**把行为契约绑定到数据类型上**，让调用方不必写死类型分支；而用 `class` 继承树硬捆“封装、实现复用与多态”则是历史弯路。Rust 砍掉了实现继承，只保留模块封装与 Trait 行为契约，并按场景拆解多态：封闭集合用 `enum + match`，调用点编译期已知用静态单态化，开放异构集合则用非侵入式 16 字节胖指针 `dyn Trait` 将绑定推迟到运行期。

---

## 1. 演进视角：OOP 的本质与弯路

### 1.1 为什么要把方法绑定到数据上？

从机器码视角看，方法调用 `rect.area()` 本质上就是普通函数 `area(&rect)`。只要调用方明确知道手里是什么具体类型，把函数绑到数据上就只是语法糖。

真正逼出“数据与行为绑定”的根本场景是**开放扩展**：假设你要写一个渲染函数 `render_all`，遍历并渲染画布上所有组件（按钮、文本框，以及未来第三方插件新增的组件）。如果数据与函数完全分离，死结会直接暴露在每一个调用方里：

```rust
// 数据归数据，函数归函数
struct Button  { label: String }
struct TextBox { text: String }

fn draw_button(b: &Button)   { /* ... */ }
fn draw_textbox(t: &TextBox) { /* ... */ }

// ❌ 调用方被迫自己维护「类型 -> 函数」的路由表
fn render_all(widgets: List<AnyWidget>) {
    for w in widgets {
        match w.kind {
            Button  => draw_button(w),
            TextBox => draw_textbox(w),
            // 未来别人新增 VideoPlayer，框架作者必须回来改 render_all 源码
        }
    }
}
```

破局的关键在于**控制权反转**：调用方不知道 `w` 该调哪个函数，**创建数据的那一方最清楚**。只有把“操作行为的契约”绑定到具体数据类型上，调用方才能面向统一契约编程，而把“到底执行哪个函数”的决定权交还给数据提供方——**多态由此才真正成立**。

### 1.2 从好解法到万能锤：实现继承的弯路

20 世纪 80–90 年代，经典 OOP 把**封装、代码复用（实现继承）、接口多态**三件正交的事全部打包进了 `class` 继承树，甚至演变成“一切皆对象”的教条。其中真正走偏的不是“接口契约”，而是**实现继承（复用父类字段与方法实现）**：

- **脆弱基类与层级僵化**：为了复用代码强行构造父子继承链，父类内部一改，子类大面积受牵连；跨维度组合需求在单继承树里根本摆不平。
- **活化石：浏览器 DOM 继承树**：`EventTarget → Node → Element → HTMLElement → HTMLInputElement` 是实现继承的经典反例——`HTMLElement` 膨胀成百余属性的上帝类，`<meta>`/`<script>` 被迫背负无用接口；`<input>` 把文本框、复选框、文件选择器全塞进同一个类；横切能力（如 `SVGElement` 与 `HTMLElement` 共享样式与焦点）被迫靠大量 WebIDL `interface mixin` 打补丁。
- **污染对象内存布局**：为了支持运行期虚函数，传统语言往往往对象头部塞入隐藏虚表指针（`vptr`）或统一堆分配对象头，哪怕你不需要多态也要为此付钱，且外部无法事后为已有类追加新接口。

Rust 的取舍极其干净：**保留封装（模块可见性 `pub`）与接口多态（`Trait`），彻底砍掉实现继承，用「组合 + 行为契约」替代继承树。**

### 1.3 砍掉继承后留下的两个问题

1. 在没有 `class` 继承、也不依赖 GC 运行时的前提下，面对**开放的异构集合**，Rust 怎么做到既不污染结构体内存布局，又能在运行期准确找到对应方法？
2. 如果并不需要混装异构对象，只是写通用代码，连运行期查找本身的开销能不能也省掉？

---

## 2. 开放异构集合与 `dyn Trait` 底层真相

### 2.1 先试 `enum + match`，直到撞上“开放集合”的墙

面对异构列表，Rust 里**第一反应并不是 `dyn Trait`**。如果所有可能的类型在编译期**封闭且可穷举**（例如表单控件只有文本框和复选框、协议指令集固定），直接用 `enum + match`（见 [3.2 枚举与匹配](/rust/03-data-modeling/02-enums)）就是最优解：元素连续存放在栈或 `Vec` 中，无额外堆分配、无间接查表，新增变体时编译器还会强制检查所有 `match` 分支。

**真正撞墙的是开放集合**：框架或库允许下游用户不断定义未知新类型，或者运行期才根据外部配置决定具体类型。此时 `enum` 写不完，必须用 **`dyn Trait`（Trait Object）** 将“数据与方法的绑定”打包带进运行期。

### 2.2 典型场景：运行期配置决定具体类型

```rust
trait Logger {
    fn log(&self, msg: &str);
}

struct ConsoleLogger; // 0 字节（ZST）

struct FileLogger {
    path: String,     // 64 位下占 24 字节
}

impl Logger for ConsoleLogger {
    fn log(&self, msg: &str) {
        println!("[Console] {msg}");
    }
}

impl Logger for FileLogger {
    fn log(&self, msg: &str) {
        println!("[File: {}] {msg}", self.path);
    }
}

// mode 在运行期读入，编译 main 时无法确定会走哪条分支
fn create_logger(mode: &str) -> Box<dyn Logger> {
    if mode == "file" {
        Box::new(FileLogger { path: "app.log".into() })
    } else {
        Box::new(ConsoleLogger)
    }
}

fn main() {
    let mode = std::env::args().nth(1).unwrap_or_else(|| "console".into());
    let logger: Box<dyn Logger> = create_logger(&mode);
    logger.log("服务启动");
}
```

编译 `main` 里的 `logger.log("服务启动")` 时，编译器只生成一份机器码，面临两个无法在编译期写死的难题：不知道该跳进 `file_log` 还是 `console_log`，也不知道该在栈上为 `logger` 留 0 字节还是 24 字节。

### 2.3 内存布局：纯净本体 + 16 字节胖指针 + `.rodata` 独立 vtable

在 Rust 里，`impl Logger for FileLogger` 只登记在编译期符号表里；编译完成后，内存中的 `FileLogger` 只是一块 24 字节的裸数据，**不带任何类型标签或 `vptr` 头**。

为了把“编译完就会消失的方法绑定”带进运行期，Rust 将虚表指针挪到**指针/引用一侧**，拼出 **16 字节胖指针 `(data_ptr, vtable_ptr)`**；同时在可执行文件的只读数据段（`.rodata`）为**每个实际转成 `dyn Trait` 的 `(具体类型, Trait)` 组合，各自生成一张独立的方法表（vtable）**：

```text
[1] main 栈帧上的 Box<dyn Logger>（固定占 16 字节）
┌───────────────────┬───────────────────┐
│     data_ptr      │    vtable_ptr     │
└─────────┬─────────┴─────────┬─────────┘
          │                   │
          ▼                   ▼
[2] 堆上纯净数据（24 B）   [3] .rodata 只读表：FILE_LOGGER_VTABLE（每个具体类型独立一份）
┌───────────────────┐   ┌──────────────────────────────────────┐
│ FileLogger {      │   │ drop_in_place: file_logger_drop      │ ← 析构函数
│   path: String    │   │ size:          24                    │ ← 释放多大堆内存
│ }                 │   │ align:         8                     │ ← 对齐要求
│ (无任何 vptr 头!) │   │ log:           file_log              │ ← 固定格位的方法指针
└───────────────────┘   └──────────────────────────────────────┘
```

走完整个生命周期就能看清它为何既无 GC 又零侵入：

1. **谁创建，谁分配并贴表**：编译 `create_logger` 自身时，`if` 分支明确知道要造 24 字节的 `FileLogger`，运行期向堆申请 24 字节并配上 `FILE_LOGGER_VTABLE`；`else` 分支面对 0 字节的 `ConsoleLogger`（ZST），直接跳过堆分配并配上 `CONSOLE_LOGGER_VTABLE`。对外返回的永远是固定 16 字节的胖指针。
2. **调用方 $O(1)$ 盲调**：运行 `logger.log("服务启动")` 时，CPU 根本不判断具体类型是谁，直接按固定偏移从随身携带的 `vtable` 中取出函数地址并跳过去：
   ```rust
   // 编译后等价伪代码
   (logger.vtable.log)(logger.data, "服务启动");
   ```
3. **释放时查表回收**：`logger` 离开作用域时，运行时顺着 `vtable_ptr` 先调 `drop_in_place(data_ptr)` 释放内部 `String`，再按 `size`/`align` 将精确字节数归还堆分配器。

### 2.4 `&dyn Trait` vs `Box<dyn Trait>`

两者在 64 位平台上都是 16 字节胖指针，区别在于所有权与数据位置：

- **`&dyn Trait`（借用胖指针，零堆分配）**：不负责分配数据，只是指向外层作用域里已有的变量（其栈槽位在编译期就已按静态大小留好）。受生命周期约束，不能从子函数返回局部借用，适合做函数参数（`fn run(l: &dyn Logger)`）或同作用域内切换引用。
- **`Box<dyn Trait>`（独占所有权，堆分配）**：命中分支在运行期把数据放进堆（ZST 除外），可跨栈帧返回或长期存入结构体与 `Vec<Box<dyn Trait>>`。多线程共享则用 `Arc<dyn Trait + Send + Sync>`。

### 2.5 由胖指针直接推出的三个高频编译坑

1. **不能裸写 `dyn Trait`**：`FileLogger` 占 24 字节、`ConsoleLogger` 占 0 字节，`dyn Logger` 在编译期大小未知（动态大小类型 DST，详见 `7.4`），无法直接放栈上，必须藏在指针背后（`&dyn` / `&mut dyn` / `Box<dyn>` / `Arc<dyn>`）。
2. **不能直接写 `dyn Read + Write`**：一个胖指针只有一个 `vtable_ptr` 槽位，塞不下两张独立的方法表。
   - 附加无方法的标记 Trait（如 `dyn Read + Send + Sync`）合法，因为不需要第二张表；
   - 需要同时动态调用两个带方法的 Trait 时，必须定义合并 Supertrait，让编译器合成一张统一 vtable：
   ```rust
   trait ReadWrite: std::io::Read + std::io::Write {}
   impl<T: std::io::Read + std::io::Write> ReadWrite for T {}
   ```
   *(Rust 1.86 起已稳定 **Trait Upcasting**，可直接把 `&dyn SubTrait` 强转为 `&dyn SuperTrait`，底层通过在子 vtable 中内嵌父 vtable 指针实现。)*
3. **Trait 对象的隐藏默认生命周期**：`Box<dyn T>` 默认等价于 `Box<dyn T + 'static>`，`&'a dyn T` 默认等价于 `&'a (dyn T + 'a)`。若把借用了局部数据的结构体放进 `Box<dyn T>`，必须显式覆写为 `Box<dyn T + 'a>`：
   ```rust
   struct TempLogger<'a>(&'a str);
   impl Logger for TempLogger<'_> { fn log(&self, _: &str) {} }

   // 去掉 + 'a 会因默认要求 'static 而编译报错
   fn make_temp<'a>(prefix: &'a str) -> Box<dyn Logger + 'a> {
       Box::new(TempLogger(prefix))
   }
   ```

---

## 3. 不需要 `dyn` 时：静态分发与单态化

很多时候我们写通用函数（如 `sort`、`render_one`），写函数时不知道未来调用方会传什么类型，因此依然需要 `Trait` 绑定行为；但**在调用方写下调用的那一行，具体类型在编译期是唯一确定的**。

此时把 `vtable` 带进运行期纯属浪费，Rust 默认走**静态分发（单态化）**（另见 [4.2 Rust 类型全景与泛型](/rust/04-type-system/02-types-and-generics) 与 [4.3 Trait 行为契约](/rust/04-type-system/03-traits)）：

```rust
trait Draw {
    fn draw(&self);
}

struct Button  { label: String }
struct TextBox { text: String }

impl Draw for Button  { fn draw(&self) { println!("按钮: {}", self.label); } }
impl Draw for TextBox { fn draw(&self) { println!("文本框: {}", self.text); } }

// 等价于 fn render_one<T: Draw>(w: &T)
fn render_one(w: &impl Draw) {
    w.draw();
}

fn main() {
    let btn = Button { label: "提交".into() };
    let input = TextBox { text: "hello".into() };
    render_one(&btn);
    render_one(&input);
}
```

编译后，两个 `impl` 块被修饰成平级的独立普通函数，`render_one` 则按实际用到的类型复制展开，调用目标在编译期直接写死（无任何运行期查找）：

```rust
// 编译后示意伪代码：无 vtable、无胖指针、无运行期查找
fn button_draw(this: &Button)   { println!("按钮: {}", this.label); }
fn textbox_draw(this: &TextBox) { println!("文本框: {}", this.text); }

fn render_one_button(w: &Button)   { button_draw(w); }
fn render_one_textbox(w: &TextBox) { textbox_draw(w); }

fn main() {
    let btn = Button { label: "提交".into() };
    let input = TextBox { text: "hello".into() };
    render_one_button(&btn);   // Release 下通常会进一步内联消失
    render_one_textbox(&input);
}
```

代价则是每多一种具体类型，编译器就会多生成一份机器码（单态化膨胀）。

---

## 4. Dyn Compatibility（原 Object Safety）

并非所有 Trait 都能写成 `dyn Trait`（完整规范见官方参考文档 [Dyn Compatibility](https://doc.rust-lang.org/reference/items/traits.html#dyn-compatibility)）。不需要死记清单，所有禁区都可以从两条物理事实直接反推：

1. **单个函数的栈帧大小必须在编译期写死**：调用 `dyn Trait` 的函数只看到 16 字节胖指针，不知道 `Self` 真实占多少字节。
2. **`.rodata` 中的 vtable 是编译期定长表**：表内格位数量和签名必须编译期固定，且只能通过胖指针访问。

### 4.1 四条经典禁区

1. **方法返回 `Self` 或按值接收 `Self`（典型反例：`Clone`）**：
   `fn clone(&self) -> Self` 要求把返回值直接放进调用方栈帧，但调用方不知道 `Self` 是 0 字节还是 24 字节，栈帧偏移量根本填不出来。同理，`PartialEq::eq(&self, other: &Self)` 也因为两个 `dyn` 背后可能是不同类型而不兼容。
2. **带泛型参数的方法**：
   `fn log_val<T: Display>(&self, val: T)` 的潜在单态化版本无穷多，不可能全部塞进编译期定长的 vtable。
3. **没有 `self` 的关联函数**：
   `fn version() -> &'static str` 没有接收者，调用方手里没有胖指针，根本找不到该查哪张 vtable。
4. **Trait 整体约束 `Self: Sized`**：
   `dyn Trait` 本身大小未知（`!Sized`），直接冲突。

### 4.2 三种工程破解手段

- **加 `where Self: Sized` 豁免（最常用）**：告诉编译器该方法只在静态分发时可用，转成 `dyn Trait` 时不进入 vtable，避免一两个方法拖死整个 Trait。标准库 [`Iterator`](https://doc.rust-lang.org/std/iter/trait.Iterator.html) 正是给 `map`、`filter` 等泛型方法全加上 `where Self: Sized`，才保住了 `&mut dyn Iterator<Item = T>`。
  ```rust
  trait Logger {
      fn log(&self, msg: &str);
      fn log_val<T: std::fmt::Display>(&self, val: T) where Self: Sized {
          self.log(&val.to_string());
      }
  }
  ```
- **把返回 `Self` 改为返回 `Box<dyn Trait>`**：破解 `Clone` 难题的标准套路（社区 `dyn-clone` crate 将其自动化）：
  ```rust
  trait Logger {
      fn log(&self, msg: &str);
      fn clone_box(&self) -> Box<dyn Logger>;
  }
  ```
- **把方法泛型参数改为 `&dyn OtherTrait`**：如 `fn log_val(&self, val: &dyn std::fmt::Display)`，参数固定为 16 字节胖指针，vtable 中只占一个固定格位。

### 4.3 高频坑：Trait 中的 `async fn`

Rust 1.75 起允许在 Trait 中直接写 `async fn`，但它**默认不兼容 `dyn Trait`**。原因与禁区 1 一致：`async fn` 脱糖后返回每个实现各自独有的匿名状态机（`impl Future`），大小各不相同。需要动态分发时，仍需将返回值显式装箱为固定大小胖指针 `Pin<Box<dyn Future<Output = T> + Send + '_>>`（工程中常用 [`async-trait`](https://docs.rs/async-trait) 宏自动生成）。

---

## 5. 工程权衡与状态建模

### 5.1 静态 vs 动态的真实代价与混合技巧

- **动态分发的真实代价**：往往不是那一次间接跳转本身，而是**彻底阻断 LLVM 内联**（进而阻断常量传播与向量化），配合 `Box<dyn T>` 时还附带堆分配与指针跳转的缓存未命中。
- **静态分发的真实代价**：拉长编译耗时、撑大二进制体积，极端热路径下反而挤占 CPU 指令缓存（I-Cache）。

工程中常用三种混合与逃生手段：

1. **Momo 模式（泛型外壳 + 非泛型内核）**：对外保留泛型人体工学，函数体第一行立刻转调非泛型内核，避免把大段业务逻辑按参数类型复制多份（标准库 `std::fs::read`、`File::open` 均采用此模式）：
   ```rust
   use std::path::Path;

   pub fn load_config(path: impl AsRef<Path>) -> Result<String, std::io::Error> {
       load_config_inner(path.as_ref()) // 外壳极小，单态化几乎零体积
   }

   fn load_config_inner(path: &Path) -> Result<String, std::io::Error> {
       std::fs::read_to_string(path)    // 内核全项目只编译一份
   }
   ```
2. **枚举分发折中**：若一个 Trait 只服务于项目内部有限几种实现，在热路径上用 `enum` 包一层替代 `Box<dyn Trait>`，可消灭堆分配与间接调用（样板多时可用 [`enum_dispatch`](https://docs.rs/enum_dispatch)）。
3. **动态转回静态的逃生舱（[`std::any::Any`](https://doc.rust-lang.org/std/any/trait.Any.html)）**：标准库为所有 `'static` 类型自动实现 `Any`，在 vtable 中携带编译期唯一 `TypeId`，支持在事件总线、插件上下文或错误检查中做 `downcast_ref::<T>()`。由于 `TypeId` 不携带生命周期信息，为守住内存安全，`Any` 严格限制只支持 `'static` 类型。

### 5.2 状态建模：OOP 状态模式 vs Rust Type-State

传统 OOP 状态模式将所有状态塞进同一个结构体字段（`Option<Box<dyn State>>`），靠运行期多态切换行为。在 Rust 中照搬这套模式会带来三重代价：非法状态操作无法在编译期拦截、每次流转都产生堆分配与虚调用、且必须套 `Option::take()` 应对所有权转移。

Rust 的惯用替代方案是 **Type-State 模式**：用**零大小类型（ZST）标记 + `PhantomData<State>`** 将状态直接编码进类型参数，为不同状态分别写 `impl Order<State>`，并让状态转移方法**按值消费 `self`** 返回新状态类型：

- **收益**：非法流转（如未支付直接发货、已支付再次改价、流转后复用旧句柄）在编译期直接报错；零堆分配、零 vtable、零额外字节开销。
- **明确边界**：Type-State 适用于**状态流转在编译期静态可知**的场景（构建器、连接握手、事务句柄）；一旦状态来自运行期外部数据（数据库/JSON 反序列化）或需要把不同状态混装进同一个 `Vec`，应果断退回 `enum`。

### 5.3 配套 Labs（`labs/oop-dispatch/`）

- **`cargo run --bin lab1_mini_dom`**：用组合树重构极简 DOM，一棵树同时演示 `enum` 封闭控件、`Box<dyn Renderable>` 开放组件、合并 Supertrait（`Interactive: Renderable + Clickable`）、`size_of` 验证纯净本体与 16 字节胖指针，以及 `where Self: Sized` 与 `+ 'a` 生命周期覆写。
- **`cargo run --bin lab2_typestate`**：订单 Type-State 状态机（`Created → Paid → Shipped → Completed / Cancelled`），包含 `PhantomData<State>` 零开销尺寸验证、可取消注释亲手触发编译拦截的非法流转反例，以及运行期异构订单列表退回 `enum` 的边界对照。
