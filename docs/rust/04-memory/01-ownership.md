# 4.1 所有权与 Drop

> **对应原书**：Ch 4.1（What Is Ownership?）、Ch 15.3（Running Code on Cleanup with the `Drop` Trait）

**核心结论**：Rust 既不要程序员肉眼配对 `malloc/free`，也不要运行期 GC 扫描，而是把每块资源的释放责任在**编译期唯一绑定到一个所有者**。默认赋值和传参执行 **Move（所有权转移）**，所有者离开作用域时由编译器自动插入 **`Drop`** 确定性释放——在零运行期开销下同时消灭二次释放（Double Free）与悬垂指针。

> 若对底层栈帧（`RSP`）、堆分配器（Allocator）与虚拟内存还不熟悉，建议先扫一眼 [Linux 01 内存全链路](/linux/01-memory-hardware-to-vma)。

---

## 一、设计哲学：内存管理光谱与编译期所有权

操作系统按 4 KB 页管住了进程间的隔离，但进程内部同一块 `rw-` 堆内存里**谁能写、何时还给分配器**，只能由语言层解决。业界走出三条路线：

- **手动管理（C / 传统 C++）**：极致性能与可控布局，但漏还导致内存泄漏、多还导致 Double Free、还后继续读导致 Use-After-Free（高危安全漏洞）。
- **运行期垃圾回收（Java / Go / Python / JS）**：安全省心，但带来 STW 停顿、额外内存膨胀、对象头开销与 CPU Cache 不友好。
- **编译期所有权（Rust）**：把「谁负责释放」做成静态类型与控制流规则（RAII 的彻底化）。编译器在每个作用域出口精准插入释放代码，**零 GC 停顿、布局贴近硬件、同时保证内存安全**——代价是把一部分心智负担前移到编译期。

---

## 二、所有权三原则与栈/堆布局

Rust 的整个内存模型建立在三条铁律之上：

1. **每个值都有一个所有者（Owner）**。
2. **同一时刻，一个值只能有一个所有者**。
3. **当所有者离开作用域时，该值被自动销毁（调用 `Drop`）**。

### 1. `String` 的真实内存布局

以 `let s1 = String::from("hello");` 为例（64 位平台）：

```text
栈上 s1 (24 字节):                  堆上缓冲区 (5 字节):
┌────────┬───────┬───────┐         ┌───┬───┬───┬───┬───┐
│ ptr    │ len=5 │ cap=5 │ ──────▶ │ h │ e │ l │ l │ o │
└────────┴───────┴───────┘         └───┴───┴───┴───┴───┘
```

- 纯栈类型（如 `i32`、`bool`、`[u8; 4]`）离开作用域时随栈指针 `RSP` 回收，无需额外清理。
- 拥有堆资源的复合类型（`String`、`Vec<T>`、`Box<T>`、文件句柄 `File`）在离开作用域时，编译器会自动生成 `Drop::drop` 调用，归还堆内存或关闭操作系统句柄。

### 2. 重新赋值会立即释放旧值

不仅离开作用域会触发 `Drop`，**给可变变量覆盖新值时，旧值也会在覆盖瞬间立刻被 `Drop`**：

```rust
let mut s = String::from("hello");
s = String::from("ahoy"); // "hello" 失去唯一所有者，此处立即 Drop 释放堆内存
println!("{s}");
```

---

## 三、Move、Copy、Clone 与 Partial Move

### 1. 为什么 `let s2 = s1` 必须 Move？

执行 `let s2 = s1;` 时，底层只按位拷贝了栈上的 24 字节头 `(ptr, len, cap)`，**绝不偷偷深拷贝堆数据**（Rust 铁律：任何隐式操作都不会触发昂贵的深拷贝）。

如果此时仍允许 `s1` 和 `s2` 同时有效，离开作用域时两者都会释放同一块 `ptr` 指向的堆内存，直接触发 **Double Free** 崩溃。因此编译器在 `let s2 = s1;` 之后**立刻在编译期废止 `s1`**：

```rust
let s1 = String::from("hello");
let s2 = s1; // Move：栈上 24 字节按位拷贝，s1 立刻失效
// println!("{s1}"); // error[E0382]: borrow of moved value: `s1`
println!("{s2}");     // OK：只有 s2 负责释放堆内存
```

函数传参与返回值遵循完全相同的 Move 规则：把 `String` 按值传入函数会把所有权移入函数体（如 [3.3](/rust/03-types-and-traits/03-collections) 中的 `s1 + &s2` 正是靠 `add(mut self, &str)` 接管 `s1` 的所有权，原地复用堆缓冲区避免拷贝）；函数返回值则把所有权移交给调用方。

### 2. `Copy` vs `Clone`（互斥边界）

- **`Copy`（按位浅拷贝，隐式自动）**：赋值或传参时直接 `memcpy` 栈上字节，**原变量依然有效**。
  - 适用前提：类型自身及所有字段都纯在栈上，且**不能实现 `Drop`**（所有标量类型、不可变引用 `&T`、函数指针、仅含 `Copy` 元素的元组和定长数组 `[T; N]`；自定义结构体需显式标注 `#[derive(Copy, Clone)]`）。
  - **为什么 `Copy` 和 `Drop` 绝对互斥？** 实现 `Drop` 意味着该类型掌管了外部资源（堆内存、锁、文件描述符），需要精确释放一次；如果允许静默按位复制，两份副本离开作用域时会释放两次，必然触发 Double Free（尝试同时实现直接报 `E0184`）。
- **`Clone`（显式深拷贝，手动调用）**：必须显式写 `s1.clone()`，在代码里用视觉信号标明“这里可能发生堆分配与全量拷贝”。

### 3. 局部移出（Partial Move）

把结构体的某个非 `Copy` 字段移走后，**整个结构体不能再整体使用**，但未移走的其余字段仍可单独访问：

```rust
struct Packet {
    id: u64,
    payload: String,
}

let pkt = Packet { id: 1, payload: String::from("data") };
let body = pkt.payload; // 仅移走 payload
println!("{}", pkt.id); // OK：id 未被移走
// println!("{}", pkt.payload); // error[E0382]: payload 已被移走
// consume(pkt);                // error[E0382]: pkt 已被部分移走，不可整体使用
```

> 离开作用域时，编译器会自动追踪字段级初始化状态，只对尚未被移走的字段调用 `Drop`。

---

## 四、确定性清理：`Drop`、`std::mem::drop` 与 `ManuallyDrop`

### 1. 自定义清理逻辑与释放顺序

任何类型都可以实现 `Drop` Trait（已在 prelude 中，无需导入），在值销毁前执行释放内存、关文件、解锁等收尾动作：

```rust
struct Guard(&'static str);

impl Drop for Guard {
    fn drop(&mut self) {
        println!("dropping {}", self.0);
    }
}

{
    let a = Guard("first");
    let b = Guard("second");
} // 输出顺序：先 dropping second，再 dropping first
```

两条必须记住的销毁顺序规则：
- **同一作用域的局部变量**：按声明**逆序（LIFO）**销毁（后创建的可能依赖先创建的）。
- **结构体的多个字段**：先执行结构体自身的 `Drop::drop`，再按字段在源码中的**声明正序**依次销毁各字段。

### 2. 提前释放：为什么禁止 `c.drop()`，必须用 `std::mem::drop(c)`？

有时需要提前释放资源（最典型场景：提前释放互斥锁 `MutexGuard`，缩小临界区）。但直接调用 `c.drop()` 会直接编译报错（`E0040`）：

- **原因**：`Drop::drop(&mut self)` 拿的是可变借用而非所有权；即使允许手动调一次，变量 `c` 在作用域末尾仍会被编译器自动再调一次 `Drop`，酿成 Double Free。
- **正确做法**：调用 prelude 中的自由函数 `drop(c)`（即 `std::mem::drop`）。它的标准库源码极其简洁，空函数体本身就是全部秘密：

```rust
pub fn drop<T>(_x: T) {}
```

`drop(c)` 按值接管 `c` 的所有权（Move 进空函数），函数立刻返回，`_x` 离开作用域被自动销毁，同时外层的 `c` 已被标记为“已移走”，作用域末尾不会二次释放。

> 注意：对实现 `Copy` 的类型（如 `i32` 或 `&T`）调用 `drop(x)` 没有任何效果——它只拷贝了一份副本丢进空函数，原变量依然有效（`clippy` 会报 `dropping_copy_types` 警告）。

### 3. 抑制自动 Drop：`ManuallyDrop<T>` 与 `mem::forget`

极少数底层场景（如 FFI 把所有权交给 C 代码、自定义容器手动管理析构顺序）需要阻止编译器自动运行 `Drop`：

- **`std::mem::ManuallyDrop<T>`**：零开销包装器，明确告知编译器跳过该值的自动 `Drop`（之后可按需在 `unsafe` 中手动 `ManuallyDrop::drop` 或 `take`）。
- **`std::mem::forget(val)`**：消费值但不运行其 `Drop`（安全函数，因为 Rust 认为**内存泄漏是安全的，不构成 UB**——详见 `4.3` 的循环引用）。

---

## 五、高频编译报错速查

- **`E0382`（使用已 Move 的值）**：变量赋值、传参或局部移出后继续访问 → 若只需只读/修改，改为传借用 `&T` / `&mut T`（见 [4.2 借用与切片](/rust/04-memory/02-borrowing)）；确需两份独立数据再显式 `.clone()`。
- **`E0040`（显式调用析构方法 `x.drop()`）**：禁止直接调 `Drop::drop` → 改为调用 `drop(x)`（`std::mem::drop`）。
- **`E0184`（同时实现 `Copy` 和 `Drop`）**：类型或其字段实现了 `Drop`，不能再派生 `Copy` → 移除 `Copy`，改用 `Clone` 或借用传递。
