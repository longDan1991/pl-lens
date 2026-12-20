# 4.2 借用与切片

> **对应原书**：Ch 4.2（References and Borrowing）、Ch 4.3（The Slice Type）

**核心结论**：借用（Reference）允许在不转移所有权的前提下临时访问数据。Rust 用一条极其精炼的编译期铁律——**「共享不可变，可变必独占（Aliasing XOR Mutability）」**——相当于在编译期给每个值加上了**零成本读写锁**，一举同时消灭悬垂指针、迭代器失效与数据竞争。

---

## 一、设计哲学：别名与可变互斥（Aliasing XOR Mutability）

绝大多数内存安全灾难（无论单线程还是多线程），拆到最底层都同时满足两个条件：**多个别名指向同一块内存（Aliasing）** + **至少一方在写入（Mutability）**。

- **单线程灾难**：一边遍历 `Vec`（持有元素引用），一边 `push` 触发扩容搬家 → 迭代器失效 / 悬垂指针。
- **多线程灾难**：两个线程无同步地并发读写同一地址 → 数据竞争（未定义行为 UB）。

Rust 的解法简单粗暴且彻底：**把「共享」和「可变」做成编译期互斥**——任意时刻，对于同一份数据，要么有**任意多个只读引用 `&T`**，要么有**唯一一个可变引用 `&mut T`**，绝不允许共存；且任何引用的存活时间绝不能超过它所指向的数据。

---

## 二、引用规则、NLL 与悬垂防护

### 1. 不可变借用 `&T` vs 可变借用 `&mut T`

引用默认不可变，且**不拥有数据**——引用离开作用域时，不会触发目标数据的 `Drop`：

```rust
fn calculate_length(s: &String) -> usize {
    s.len() // 只读借用，不拿走所有权
}

fn append_world(s: &mut String) {
    s.push_str(", world"); // 可变借用，可原地修改
}

let mut s = String::from("hello");
let len = calculate_length(&s); // OK：传不可变引用
append_world(&mut s);           // OK：s 必须声明为 mut
```

**两条经典冲突反例**：

```rust
let mut s = String::from("hello");

// 反例 1：同时存在两个可变引用（E0499）
let r1 = &mut s;
let r2 = &mut s;
// println!("{r1}, {r2}"); // error[E0499]: cannot borrow `s` as mutable more than once

// 反例 2：不可变引用与可变引用同时活跃（E0502）
let r1 = &s;
let r2 = &mut s;
// println!("{r1}, {r2}"); // error[E0502]: cannot borrow `s` as mutable because it is also borrowed as immutable
```

### 2. NLL（Non-Lexical Lifetimes，非词法生命周期）

早期 Rust 的借用作用域一直拖到所在花括号 `}` 结束；现代 Rust 在 MIR 层启用了 **NLL**：**一个引用的活跃期在它「最后一次被使用」的那一行立刻结束**，而不是拖到代码块末尾：

```rust
let mut s = String::from("hello");

let r1 = &s;
let r2 = &s;
println!("{r1} and {r2}"); // r1、r2 最后一次使用在此结束！

let r3 = &mut s;           // 完全合法：此时已无活跃的不可变借用
println!("{r3}");
```

> **直觉判断法**：画一条线连接某个引用的「创建行」到「最后一次使用行」；只要不存在另一条冲突借用的线与它重叠，就能通过借用检查。

### 3. 杜绝悬垂引用（Dangling Reference）

函数绝不能返回指向其内部局部变量的引用——函数返回时栈帧立刻销毁，返回引用必然指向无效栈内存：

```rust
// 编译报错 E0106 / E0515：s 在函数结束时被 Drop，无法返回它的引用
// fn dangle() -> &String {
//     let s = String::from("hello");
//     &s
// }

// 正解：直接按值返回，转移所有权给调用方
fn no_dangle() -> String {
    String::from("hello")
}
```

---

## 三、进阶实战：重借（Reborrowing）与拆分借用

### 1. Reborrowing（隐式重借）

`&T` 实现了 `Copy`（复制一个 8 字节只读指针毫无风险），但 **`&mut T` 没有实现 `Copy`**（否则瞬间造出两个指向同一内存的可变别名）。

那为什么把 `r: &mut String` 传给函数之后，`r` 还能继续用，没有被 Move 报废？

```rust
fn push_exclaim(s: &mut String) {
    s.push('!');
}

let mut text = String::from("hi");
let r: &mut String = &mut text;
push_exclaim(r); // 看似 Move 了 r，其实编译器自动重写为 push_exclaim(&mut *r)
println!("{r}"); // OK：临时重借在函数返回时结束，r 恢复活跃
```

这就是 **Reborrowing（重借）**：在明确期望 `&mut T` 的函数参数位置，编译器自动把 `r` 展开为 `&mut *r`（借用 `r` 指向的数据，暂停 `r` 直到子借用结束）。注意泛型位置 `fn f<T>(x: T)` 不会触发自动重借，传 `r` 会真正 Move 掉 `r`。

### 2. 拆分借用（Split Borrows）

借用检查器足够聪明，能识别**同一结构体的不同字段互不重叠**，允许同时借用不同字段：

```rust
struct Pair { left: i32, right: i32 }

let mut p = Pair { left: 1, right: 2 };
let l = &mut p.left;
let r = &mut p.right; // OK：编译器知道 left 和 right 在内存中互不相交
*l += 10;
*r += 20;
```

> **注意边界**：如果是数组或 `Vec`（如 `&mut v[0]` 和 `&mut v[1]`），编译器在编译期无法证明两个运行期下标不等，会直接拒绝；此时用标准库提供的 **`v.split_at_mut(mid)`**（底层经 `unsafe` 封装的安全拆分接口）即可合法拿到两段互不重叠的可变切片。

---

## 四、切片（Slice）：带长度的胖指针视图

### 1. 为什么用切片替代裸下标？

如果一个函数返回“第一个单词的结束下标 `usize`”，这个整数与原 `String` 彻底脱钩——哪怕后续 `s.clear()` 清空了字符串，那个 `usize` 依然留着，极易酿成越界或逻辑错乱。

**切片（`&str`、`&[T]`）把「数据视图」和「对原集合的不可变借用」绑在了一起**：只要切片还活着，编译器就禁止修改或清空原集合：

```rust
fn first_word(s: &str) -> &str {
    for (i, &b) in s.as_bytes().iter().enumerate() {
        if b == b' ' {
            return &s[..i];
        }
    }
    s
}

let mut s = String::from("hello world");
let word = first_word(&s); // word 持有对 s 的不可变借用
// s.clear();              // error[E0502]: word 仍在后面使用，禁止可变借用 s！
println!("{word}");
```

### 2. 切片的内存布局（16 字节胖指针）

在 64 位平台上，普通引用 `&i32` 占 **8 字节**（仅存地址），而切片 `&str` / `&[T]` 占 **16 字节**（**胖指针 Fat Pointer** = `起始元素指针 ptr` + `元素/字节长度 len`）：

```text
栈上 s (String, 24B): [ ptr ──────┬──▶ 堆: ['h','e','l','l','o',' ','w','o','r','l','d'] ]
                      [ len=11    │                                  ▲                  ]
                      [ cap=11    │                                  │                  ]
栈上 world (&str, 16B):           │    [ ptr ────────────────────────┘ | len=5 ]         
```

- **切片语法糖**：`&s[0..5]` 等价于 `&s[..5]`；`&s[6..s.len()]` 等价于 `&s[6..]`；`&s[..]` 借用全部。
- **字符串字面量本身就是切片**：`let s: &'static str = "hello";` 里的 `s` 是指向二进制只读段（`.rodata`）的不可变切片。
- **通用数组/容器切片**：对任意 `[T; N]` 或 `Vec<T>` 均可取切片 `&[T]` / `&mut [T]`（例如 `let slice: &[i32] = &a[1..3];`）。

### 3. 函数参数选型铁律

- 接收只读字符串 → 一律写 **`s: &str`**（别写 `&String`），通过 Deref Coercion 同时兼容字符串字面量、`&str` 切片与 `&String`。
- 接收只读序列 → 一律写 **`xs: &[T]`**（别写 `&Vec<T>`），同时兼容定长数组 `&[T; N]`、`&Vec<T>` 与局部切片。

---

## 五、高频编译报错速查

- **`E0596`（通过 `&T` 修改数据）**：`&` 引用默认不可变 → 将源变量与引用均改为 `mut` / `&mut`。
- **`E0499`（同时存在多个 `&mut`）**：同一数据同时有两个活跃可变借用 → 缩短第一个引用的使用区间（利用 NLL），或用 `{}` 隔离作用域；结构体不同字段可拆分借用，切片用 `split_at_mut`。
- **`E0502`（同时存在 `&` 和 `&mut`）**：如持有 `let first = &v[0]` 或切片后调用 `v.push()` / `s.clear()` → 先读完/拷贝所需数据，再修改原集合。
- **`E0505` / `E0506`（在被借用期间 Move 或覆盖原值）**：还有引用指向 `x` 时把 `x` 移走或重新赋值 → 等待引用最后一次使用结束后再操作 `x`。
- **`E0106` / `E0515`（返回局部变量的引用）**：函数返回指向内部栈变量的引用 → 改为按值返回所有权（`String` / `Vec<T>`）。
