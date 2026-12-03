# 4.3 智能指针

> **对应原书**：Ch 15（Smart Pointers：15.1 / 15.2 / 15.4 / 15.5 / 15.6；15.3 `Drop` 已并入 [4.1](/rust/04-memory/01-ownership)）

**核心结论**：普通引用 `&T` 只借用数据，而**智能指针是拥有数据、且通常实现了 `Deref` 与 `Drop` 的结构体**（其实 `String` 和 `Vec<T>` 广义上也是智能指针）。它们是所有权系统的**受控逃生舱**：在编译期静态规则过于保守、无法表达图结构或共享可变状态时，按需将部分检查精准推迟到运行期。

---

## 一、设计哲学：RAII 与“受控的逃生舱”

编译期静态分析本质上是**保守的**——凡是编译器无法在编译期 100% 证明安全的结构（例如：多条边同时指向同一个图节点、不可变接口内部需要写缓存或统计计数），借用检查器都会直接拒绝。

Rust 的解法不是放弃安全，而是提供一组标准库逃生舱，把**所有权**与**借用检查**的时机做精细拆解：

- **唯一所有权 + 编译期借用检查**（默认、零开销）：`Box<T>`
- **共享所有权 + 运行期引用计数**：`Rc<T>`（单线程） / `Arc<T>`（多线程）
- **内部可变性 + 运行期借用检查**：`Cell<T>` / `RefCell<T>`（单线程）、`Mutex<T>` / `RwLock<T>`（多线程）

> **底层唯一入口**：整个 Rust 语言里，任何绕过“不可变引用禁止修改”规则的内部可变性类型（`Cell`、`RefCell`、`Mutex`、`Atomic*`），底层全部唯一建立在标准库原语 **`UnsafeCell<T>`** 之上。绕开 `UnsafeCell` 直接把 `&T` 强转 `*mut T` 写入属于未定义行为（UB）。

---

## 二、`Box<T>`：堆上独占所有权

`Box<T>` 是最纯粹的智能指针：把值 `T` 放到堆上，栈上只留一个指针（64 位平台普通类型占 **8 字节**，若 `T` 是动态大小类型如 `dyn Trait` 或 `[u8]` 则占 **16 字节**胖指针）。离开作用域时自动 `Drop` 释放堆内存，**除了堆分配本身外零额外运行期开销**。

### 三大高频使用场景

1. **打破递归类型的无限大小（`E0072`）**
   编译器必须知道每个类型在栈上占多少字节。递归枚举直接嵌套自身会导致大小无穷大，塞进 `Box<T>` 后栈上只需固定 8 字节指针：

```rust
// enum List { Cons(i32, List), Nil } // error[E0072]: recursive type has infinite size

enum List {
    Cons(i32, Box<List>), // 固定大小：tag + i32 + 8B 指针
    Nil,
}
```

2. **转移大块数据时避免栈拷贝**
   如果一个结构体本身在栈上占几 KB，直接 Move 可能产生较大的栈字节拷贝；放进 `Box<LargeStruct>` 后，Move 永远只拷贝 8 字节指针，堆上本体纹丝不动。
3. **持有动态大小类型（DST）与 Trait 对象**
   如 `Box<dyn Summary>`（异构集合与动态分发，见 [3.4](/rust/03-types-and-traits/04-generics-traits)）、`Box<str>` / `Box<[T]>`（创建后不再增删，省去 `String`/`Vec` 的 8 字节 `cap` 字段）。

---

## 三、`Deref`、`DerefMut` 与隐式解引用强制转换

实现 `std::ops::Deref` Trait 后，智能指针就可以像普通引用一样使用 `*` 解引用，并自动触发 **Deref 强制转换（Deref Coercion）**。

### 1. `*y` 的编译期脱糖

```rust
use std::ops::Deref;

struct MyBox<T>(T);

impl<T> Deref for MyBox<T> {
    type Target = T; // 关联类型
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

let y = MyBox(5);
assert_eq!(5, *y); // 编译器展开为: *(y.deref())，每次 * 只展开一次，不会无限递归
```

> **为什么 `deref(&self)` 返回 `&Target` 而不是直接返回 `Target`？** 若按值返回，每次 `*y` 都会把内部值 Move 出来导致智能指针失效；返回引用后再做内置解引用，才能安全借用内部数据。

### 2. Deref Coercion（链式自动转换）

在函数传参或方法调用时，若传入 `&T` 而形参期望 `&U`，编译器会自动连续调用 `Deref::deref` 直到类型匹配：

```rust
fn hello(name: &str) { println!("Hello, {name}"); }

let m = Box::new(String::from("Rust"));
hello(&m); // 编译期自动链式展开: &Box<String> -> &String -> &str（零运行期成本）
```

三条可变性转换铁律（`DerefMut` 对应可变解引用）：
- `&T` → `&U`（需 `T: Deref<Target = U>`）
- `&mut T` → `&mut U`（需 `T: DerefMut<Target = U>`）
- `&mut T` → `&U`（**可变可降级为不可变**；反之 `&T` 绝不能升级为 `&mut U`）

---

## 四、`Rc<T>` 与 `Weak<T>`：单线程共享所有权

当一份堆数据需要被多个所有者共同持有，且编译期无法确定谁最后结束使用时（如树、图、共享只读配置），使用引用计数智能指针 **`Rc<T>`**（Reference Counted）。

### 1. `Rc<T>` 的工作方式与惯用法

```rust
use std::rc::Rc;

let a = Rc::new(String::from("shared")); // strong_count = 1
let b = Rc::clone(&a);                   // strong_count = 2（仅计数 +1，不深拷贝数据）
{
    let c = Rc::clone(&a);               // strong_count = 3
}                                        // c Drop: strong_count = 2
// 当最后一个 Rc 离开作用域、strong_count 归零时，堆数据才真正被 Drop 释放
```

- **惯用 `Rc::clone(&a)` 而非 `a.clone()`**：两者行为完全相同，但 `Rc::clone` 在代码审阅时一目了然——它只是 O(1) 整数加 1，不是昂贵的深拷贝。
- **两大限制**：① **`Rc<T>` 仅提供只读访问（`&T`）**，防止多所有者同时修改引发别名冲突；② **`Rc<T>` 仅限单线程**（计数是非原子的，跨线程编译直接报错，多线程请用 `Arc<T>`）。

### 2. 循环引用泄漏与 `Weak<T>` 破环

如果把 `Rc<T>` 和内部可变性 `RefCell<T>` 组合，让节点 A 持有指向 B 的 `Rc`，B 又持有指向 A 的 `Rc`，就会形成**循环引用**：离开作用域时两者 `strong_count` 都停在 `1` 永远无法归零，造成**内存泄漏**。

> Rust 的安全承诺是**杜绝未定义行为（UB）**，并不承诺杜绝一切内存泄漏（内存泄漏是安全的，不会造成内存越界或 Use-After-Free）。

**标准破环手段：用 `Weak<T>` 表达“非拥有型引用”**（例如树结构中，父节点用 `Rc<Node>` 拥有子节点，子节点用 `Weak<Node>` 指向父节点）：

```rust
use std::cell::RefCell;
use std::rc::{Rc, Weak};

struct Node {
    value: i32,
    parent: RefCell<Weak<Node>>,     // 弱引用：不增加 strong_count，不影响父节点释放
    children: RefCell<Vec<Rc<Node>>>,
}

let leaf = Rc::new(Node { value: 3, parent: RefCell::new(Weak::new()), children: RefCell::new(vec![]) });
let branch = Rc::new(Node { value: 5, parent: RefCell::new(Weak::new()), children: RefCell::new(vec![Rc::clone(&leaf)]) });

*leaf.parent.borrow_mut() = Rc::downgrade(&branch); // Rc -> Weak（weak_count +1）

// 使用 Weak 前必须调用 upgrade() -> Option<Rc<Node>>，防止目标已被释放
if let Some(parent) = leaf.parent.borrow().upgrade() {
    println!("parent = {}", parent.value);
}
```

---

## 五、内部可变性与完整选型矩阵

**内部可变性（Interior Mutability）**允许你在只持有不可变引用 `&T` 的前提下安全修改内部数据——把借用规则检查从编译期推迟到运行期。

### 1. `RefCell<T>` 与运行期借用避坑

`RefCell<T>` 在内部维护一个运行期借用计数器：
- `cell.borrow()` → 返回守卫 `Ref<'_, T>`（共享计数 +1）；
- `cell.borrow_mut()` → 返回守卫 `RefMut<'_, T>`（独占标记）；
- **若同一时刻违反“多读或一写”规则，程序在运行期立刻 `panic!`**（`already borrowed: BorrowMutError`）。

```rust
use std::cell::RefCell;
use std::rc::Rc;

// 单线程「多所有者 + 可修改」经典组合
let shared = Rc::new(RefCell::new(vec![1, 2]));
let handle = Rc::clone(&shared);

handle.borrow_mut().push(3); // 通过不可变句柄修改内部 Vec
assert_eq!(*shared.borrow(), vec![1, 2, 3]);
```

**避坑铁律**：尽量让 `Ref` / `RefMut` 守卫的作用域极短（用完立刻释放或显式 `drop(guard)`），**绝不在持有 `borrow_mut()` 期间调用可能再次借用同一个 `RefCell` 的回调函数**；不确定时可用非 panic 版本 `try_borrow()` / `try_borrow_mut()`。

### 2. `Cell<T>` vs `RefCell<T>` 与多线程全景选型

| 类型 | 线程安全 | 核心机制与代价 | 适用场景 |
|---|---|---|---|
| **`Cell<T>`** | 单线程 | **按值进出**（`get`/`set`/`replace`），不交出内部引用，**零运行期计数开销、永不 panic** | `Copy` 小类型（计数、标志位）或 `Option::take` 替换 |
| **`RefCell<T>`** | 单线程 | 运行期借用计数，返回 `Ref`/`RefMut` 守卫，违规则 **panic** | 需要借用内部大对象（`Vec`/`HashMap`）、测试 Mock、单线程图/树 |
| **`OnceCell<T>`** | 单线程 | 最多初始化一次，之后零开销只读借用 | 单线程延迟初始化（Lazy Init） |
| **`Atomic*`** | 多线程 | CPU 硬件原子指令，无锁 | 跨线程计数器、状态标志位 |
| **`Mutex<T>`** | 多线程 | 互斥锁，竞争时阻塞线程（而非 panic） | 多线程共享可变状态（常配 `Arc<Mutex<T>>`） |
| **`RwLock<T>`** | 多线程 | 读写锁（多读并发、写独占） | 读远多于写的多线程共享数据 |
| **`OnceLock<T>`** | 多线程 | 线程安全的单次初始化（全局静态变量配 `LazyLock<T>`） | 全局配置、正则表达式等只初始化一次的共享常量 |

---

## 六、内存占用速查（64 位平台）与高频报错

### 1. 常见指针 `size_of` 速查

- `Box<T>` / `&T` / `Rc<T>` / `Arc<T>`（`T: Sized`）：均占 **8 字节**（1 个指针宽度）。
- `Box<dyn Trait>` / `&dyn Trait` / `&[T]` / `&str`：均占 **16 字节**（胖指针 = 数据指针 + vtable 或长度）。
- `Option<Box<T>>` / `Option<&T>` / `Option<Rc<T>>`：得益于 Niche 优化（非空指针），依然仅占 **8 字节**。
- `RefCell<T>`：`size_of::<T>() + 8` 字节（多 1 个 `isize` 运行期借用计数，无堆分配）。

### 2. 高频报错速查

- **`E0072`（递归类型大小无限）**：枚举或结构体直接嵌套自身 → 用 `Box<Self>` 或 `Rc<Self>` 引入指针间接层。
- **`E0614`（无法解引用 `*x`）**：自定义包装类型未实现 `Deref` → 实现 `std::ops::Deref`。
- **`E0277`（`Rc<T>` / `RefCell<T>` 无法跨线程发送）**：未实现 `Send`/`Sync` → 换用 `Arc<Mutex<T>>` 或 `Arc<RwLock<T>>`（见 `5.1 多线程并发`）。
- **运行期 `panic: already borrowed: BorrowMutError`**：`RefCell` 同时存在活跃的 `borrow` 与 `borrow_mut` → 缩小守卫作用域、提前 `drop(guard)`，或拆成更细粒度的 `Cell`/`RefCell` 字段。
