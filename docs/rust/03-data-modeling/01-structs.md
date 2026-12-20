# 3.1 结构体与方法

> **对应原书**：Ch 5.1（Defining and Instantiating Structs）、Ch 5.3（Method Syntax）

**核心结论**：Rust 没有 `class`，而是把**数据布局（`struct`）**与**行为附着（`impl`）**彻底分离。可变性属于绑定而非单个字段，方法调用自带自动引用/解引用，编译器默认可重排字段以压缩内存对齐空洞。

---

## 一、设计哲学：为什么把 `struct` 和 `impl` 拆开？

传统面向对象语言把数据字段、方法实现、继承层次全部捆绑在 `class` 里；Rust 刻意只保留纯粹的数据聚合体 `struct`，把行为放到独立的 `impl` 块中：

- **数据布局纯净**：`struct` 只描述内存里存什么，没有隐式虚表指针（vtable）或父类头开销。
- **行为可按需扩展**：同一个类型可以拥有多个 `impl` 块，既可以按职责分组，也为后续的 Trait 实现与条件泛型实现（如只对 `T: Ord` 提供某些方法）铺路。
- **组合替代继承**：复用数据靠嵌套字段，复用行为靠 Trait，天然规避脆弱基类问题（详见 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。

---

## 二、三种结构体形态

### 1. 具名字段结构体（Named-field Struct）

```rust
struct User {
    active: bool,
    username: String,
    email: String,
    sign_in_count: u64,
}

fn build_user(email: String, username: String) -> User {
    User {
        active: true,
        username, // 字段初始化简写（同名变量可省去 username: username）
        email,
        sign_in_count: 1,
    }
}
```

**两条核心规则**：

- **整体可变性**：Rust 不允许只把某个字段标记为 `mut`。要改字段，整个实例绑定必须是 `let mut user = ...;`（需要细粒度内部可变性时，靠 `Cell`/`RefCell` 等类型在类型层显式表达，见 `4.3 智能指针`）。
- **结构体更新语法（`..base`）**：复用另一个实例的其余字段，`..user1` 必须放在最后：

```rust
let user2 = User {
    email: String::from("new@example.com"),
    ..user1 // 注意：未覆盖的非 Copy 字段（如 username: String）会从 user1 Move 进 user2
};
// println!("{}", user1.username); // 编译报错：username 已被移走
// println!("{}", user1.email);    // OK：email 未被移走，仍可单独访问
```

### 2. 元组结构体（Tuple Struct）

只有字段类型、没有字段名，通过 `.0` / `.1` 或模式解构访问：

```rust
struct Color(u8, u8, u8);
struct Point(u8, u8, u8);
```

即使内部字段类型完全相同，`Color` 和 `Point` 也是**互不兼容的独立类型**——这是 Rust **Newtype 模式**的基础，零运行期开销就能在编译期防止“把像素坐标错传给 RGB 颜色”这类参数混淆。

### 3. 类单元结构体（Unit-like Struct）

没有任何字段，行为类似单元类型 `()`：

```rust
struct AlwaysEqual;
let subject = AlwaysEqual;
```

它在内存里占 **0 字节（ZST）**，主要用于在类型层挂载 Trait 实现，或在状态机（Type-State）中充当纯编译期标记。

---

## 三、方法与关联函数（`impl` 块）

### 1. 三种 `self` 接收者

`impl` 块内首个参数为 `self` 的函数称为**方法**，`Self` 是当前 `impl` 目标类型的别名：

- **`&self`**（`self: &Self` 简写）：**只读借用**，最常用，调用后原实例完好无损。
- **`&mut self`**（`self: &mut Self` 简写）：**可变借用**，需要原地修改字段时使用（要求调用方实例绑定为 `mut`）。
- **`self`**（`self: Self` 简写）：**获取所有权（消费实例）**，调用后原变量失效；常用于类型转换（如 `into_bytes(self)`）或防止调用方继续使用旧状态。

```rust
struct Rectangle {
    width: u32,
    height: u32,
}

impl Rectangle {
    // 关联函数（无 self）：常用作构造器，通过 Rectangle::square(10) 调用
    fn square(size: u32) -> Self {
        Self { width: size, height: size }
    }

    // 只读方法
    fn area(&self) -> u32 {
        self.width * self.height
    }

    // 可变方法
    fn scale(&mut self, factor: u32) {
        self.width *= factor;
        self.height *= factor;
    }

    // 与字段同名的 Getter：rect.width() 调方法，rect.width 读字段
    fn width(&self) -> u32 {
        self.width
    }
}
```

> 同名方法在封装模块私有字段时极常用：把字段设为私有、把同名只读方法设为 `pub`，对外暴露只读视图。

### 2. 为什么 Rust 没有 `->` 运算符？

在 C/C++ 中，值调用用 `.`，指针调用必须写 `->`（即 `(*p).method()`）。Rust 方法调用采用**自动引用与解引用（Automatic Referencing and Dereferencing）**：

当你写 `p.area()` 或 `p.scale(2)` 时，编译器根据方法签名中的接收者类型（`&self` / `&mut self` / `self`），自动在 `p` 上补齐 `&`、`&mut` 或 `*`。因此 `p1.distance(&p2)` 与 `(&p1).distance(&p2)` 完全等价。

### 3. 关联函数（Associated Functions）

`impl` 块内**不以 `self` 为首参**的函数叫关联函数，通过命名空间语法 `Type::func(...)` 调用（如 `String::from`、`Rectangle::square`）。Rust 没有特殊的构造函数语法，惯例是用名为 `new` 的关联函数返回 `Self`。

### 4. 编译期脱糖：关联记在哪？为什么不直接写自由函数？

既然 `struct` 是纯净的内存布局，那 `impl` 里的方法关联记在什么地方？答案是：**运行期根本不记，只存在于编译期的符号表里**。

```rust
// 源码写法
let a = rect.area();

// 编译后等价于普通静态函数调用（常直接内联，struct 内存里零额外开销）
let a = Rectangle::area(&rect);
```

- **静态分发（常规 `impl`）**：编译期已确定 `rect` 的具体类型，`rect.area()` 直接翻译为静态函数调用，把 `&rect` 传入首个参数寄存器。`struct` 实例里只有裸字段字节，不带任何类指针或元数据头。
- **动态分发（`&dyn Trait`）**：即便需要运行期查表，Rust 也把 vtable 指针放在**胖指针 `(data_ptr, vtable_ptr)`** 这一侧，而不像 C++ 虚函数那样往对象头部塞 `vptr`——**`struct` 本体永远保持纯净**（详见 [8.3 OOP 与动态分发](/rust/08-abstractions/03-oop-dispatch)）。

既然底层等价于自由函数 `fn rect_area(r: &Rectangle)`，为什么还要经 `impl` 绕一遍？因为它在**零运行期成本**下拿走了 OOP 最有价值的四项收益：

1. **命名归属与可发现性**：不同类型都能叫 `.area()` / `.len()`，不必手动加前缀；敲下 `rect.` 即可通过 IDE 看到该类型的全部能力。
2. **链式调用手感**：`input.trim().parse().unwrap()` 从左到右顺读，不必写成从里往外嵌套的 `unwrap(parse(trim(input)))`。
3. **自动引用 / 解引用**：方法调用自动按 `self` 签名补 `&`、`&mut` 或 `*`；自由函数不会做这套转换。
4. **Trait 多态入口**：只有挂在类型上的方法才能抽象成泛型约束或 `dyn Trait` 动态分发。

---

## 四、内存布局与调试输出

### 1. 字段重排与 `#[repr(Rust)]`

默认情况下（`#[repr(Rust)]`），Rust **不保证**结构体字段在内存里按源码声明顺序排列——编译器会按对齐要求自动重排字段以消除不必要的填充空洞（Padding）：

```rust
struct Compact {
    a: u8,  // 1 字节
    b: u32, // 4 字节
    c: u8,  // 1 字节
}
// 编译器通常会重排为 b(4) + a(1) + c(1) + padding(2) = 8 字节，而非按声明顺序的 12 字节
```

> 若结构体需要跨 FFI 与 C 代码共享内存布局，必须显式标注 `#[repr(C)]` 禁止重排（详见 `7.4 Unsafe 与 FFI`）。

### 2. 调试打印：`#[derive(Debug)]` 与 `dbg!`

Rust 编译后会抹掉字段名等运行期反射元数据，因此自定义结构体默认不能用 `{}` 或 `{:?}` 打印。开发调试时最常用两种手段：

- **`#[derive(Debug)]`**：在结构体上加派生属性，让编译器在编译期自动生成调试格式化代码，之后可用 `{:?}`（单行）或 `{:#?}`（缩进美化）打印。
- **`dbg!(&expr)`**：打印「文件名:行号 + 表达式源码 + 值」到 `stderr` 并把表达式原样返回。注意 `dbg!` 会拿走传入值的所有权，不想移走时传引用 `dbg!(&rect)`。

---

## 五、高频编译报错速查

- **`E0594`（无法修改不可变字段）**：试图修改 `user.email = ...` 但 `user` 未声明 `mut` → 改为 `let mut user`。
- **`E0382`（更新语法触发局部 Move）**：使用 `..user1` 后继续把 `user1` 整体传入函数或访问已被移走的非 `Copy` 字段 → 提前 `.clone()`，或只访问未被移走的字段。
- **`E0277`（未实现 `Debug`）**：`println!("{rect:?}")` 报错 → 在结构体定义上方补 `#[derive(Debug)]`。
