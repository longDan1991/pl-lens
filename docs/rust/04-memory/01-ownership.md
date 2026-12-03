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

> **追到底层的两个元概念**：Rust 编译器本身甚至不认识“堆”（`Vec` / `String` 只是标准库封装 `alloc`/`dealloc` 裸指针的普通类型）。语言内核真正提供的元概念只有两条：**① 默认仿射类型（Move-by-default，值默认最多消费一次）** + **② 作用域确定性 `Drop`**。因此所有权不仅管堆内存，也同样管纯栈的 OS 句柄（`File` 就是 4B `i32` fd）、锁守卫（`MutexGuard`）与纯逻辑状态机（Type-State）。

---

## 二、所有权三原则、栈/堆布局与覆盖释放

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

- **栈清理机制**：纯栈类型（如 `i32`、`bool`、`[u8; 4]`）离开作用域时无需 `Drop`，CPU 只执行 1 条指令 **`add rsp, N`** 拨回栈指针（< 1 ns），**不会把旧数据清零**，留待下次函数调用覆盖；整块线程栈直到线程退出才归还 OS。
- **堆清理机制**：拥有堆或系统资源的类型（`String`、`Vec<T>`、`Box<T>`、`File`）在离开作用域时自动调 `Drop::drop`（堆内存通常先还给用户态分配器复用于空闲池，同样不清零；密码/私钥等敏感数据需用 `zeroize` 在 `Drop` 时强制覆写为 `0`）。

### 2. 覆盖赋值 vs 遮蔽：旧值何时被 Drop？

给可变变量覆写新值时，旧值会在**覆写前瞬间**立刻被 `Drop`，不会因为失去变量名而泄漏：

```rust
let mut s = String::from("hello");
s = String::from("ahoy");
```

编译器在 MIR 中把这行赋值拆成精准的 3 步：

```rust
let _tmp = String::from("ahoy"); // 1. 先算右边（支持 s = format!("{s}!") 且保证 panic 安全）
drop_in_place(&mut s);           // 2. 此时 s 仍指向 "hello"，立刻释放其堆内存
s = move _tmp;                   // 3. 把 _tmp 的 24B 头覆写进 s 的栈槽
```

对照**遮蔽（Shadowing）**：`let s = String::from("hello"); let s = String::from("ahoy");` 开了**两个独立栈槽**。变量名只存在于源码里，编译后机器码只认栈偏移地址——旧 `s` 虽然喊不出名字了，但编译器仍会在**作用域结束 `}` 时**按逆序精准把它 `Drop` 掉。

---

## 三、Move、Copy 与 Clone：物理动作相同，语义截然不同

### 1. 拆穿词义混淆：Move 也会拷贝栈字节

执行 `let b = a;` 时，无论 `a` 是 `i32` 还是 `String`，**CPU 层的物理动作一模一样——都是按位浅拷贝（`memcpy`）栈上的字节**，Rust 绝不在赋值时偷偷深拷贝堆数据。

`Copy` 和 `Move` 区分的根本不是“拷不拷字节”，而是**拷完之后，旧变量 `a` 还允许继续活着吗**：

- **`Copy` 语义** = 栈字节浅拷贝 + **旧变量继续有效**（`let a = 10; let b = a;` 是 Copy 不是 Move，栈上造出两份独立的 `10`，各归各的主人；`a` 仍受所有权约束，决定 `&a` 的最长存活期）。
- **`Move` 语义** = 栈字节浅拷贝 + **旧变量在编译期作废**（失效的是变量绑定对值的访问入口，堆上数据仍完好；防止 `String` 等类型离开作用域时 Double Free）。

```rust
let s1 = String::from("hello");
let s2 = s1; // Move：栈上 24B 按位拷贝，编译期立刻废止 s1（Release 优化下常连 24B 拷贝都省掉）
// println!("{s1}"); // error[E0382]: borrow of moved value: `s1`
println!("{s2}");     // OK：只有 s2 负责在作用域末尾 Drop
```

> **编译期作废 vs 运行期 Drop**：Move 这一行**不会**调用 `Drop`，堆数据原封不动活着。编译器只是在 MIR 状态账本里把 `s1` 标为“已移走”，后续访问直接报 `E0382`，且作用域末尾跳过 `s1`、只给 `s2` 插入释放代码。（唯一运行期特例：若 Move 发生在 `if` 运行期分支内，编译器会插一个 1 字节栈标志 **Drop Flag**，在作用域末尾按标志决定是否释放。）

### 2. 真实工程里「非 Move 不可」的 5 类场景

教科书的 `let b = a;` 只是极简演示；真实代码里 Move 是实现**零拷贝**与**状态安全**的核心武器：

1. **组装进容器或结构体**：`users.push(name);`、`User { name, age: 18 }` —— 把堆内存保管权零拷贝移交给容器/结构体。
2. **函数返回给调用方**：`fn load_cfg() -> Config` —— 函数结束栈帧销毁，堆数据必须 Move 出去才能继续存活。
3. **跨线程 / 跨任务移交**：`tx.send(req);`、`thread::spawn(move || ...)` —— 零拷贝交接的同时废止原线程访问权，直接消灭数据竞争。
4. **零拷贝类型变形**：`s.into_bytes()`（`String → Vec<u8>`）、`v.into_boxed_slice()`、Builder 链式调用 —— 接管 `self` 才能原地复用堆缓冲区换壳返回（如 [3.3](/rust/03-types-and-traits/03-collections) 中 `s1 + &s2` 的 `add(mut self, &str)`）。
5. **消费旧状态 / Type-State**：`UnpaidOrder::pay(self) -> PaidOrder` —— 哪怕结构体 0 字节堆分配，靠 Move 吃掉旧值吐出新类型，即可在编译期杜绝“同一订单重复支付”或“向已关闭连接发包”。

**一句话选型**：临时读/改且调用方还要用 → **借用（`&T`/`&mut T`）**；交出保管权、零拷贝变形或消费状态 → **大胆 Move**；两处都需长期独立副本 → 显式 **`.clone()`**（或用 `Rc`/`Arc` 共享，见 [4.3 智能指针](/rust/04-memory/03-smart-pointers)）。

### 3. `Copy` Marker Trait 与 `Copy × Drop` 四种组合

`Copy` 是标准库里的**标记 Trait（Marker Trait）**，花括号里没有任何方法（`pub trait Copy: Clone {}`），本质是程序员向编译器递交的一张**“按位浅拷贝后允许旧变量继续存活的通行证”**。

- **为什么不让编译器按“有没有堆分配”自动推导 `Copy`？**
  1. **唯一凭证 / 句柄**：`struct OneTimeToken(u64);` 虽是纯整数，但语义上必须只能消费一次；
  2. **大块纯栈数据**：`struct Buffer([u8; 65536]);` 若自动 `Copy`，每次传参会偷偷 `memcpy` 64 KB；
  3. **API 兼容契约**：公开结构体一旦标为 `Copy`，日后新增一个 `String` 字段就会破坏所有下游代码。
- **自定义结构体何时能加 `#[derive(Copy, Clone)]`？** 必须同时满足：**所有字段均实现 `Copy`**（纯栈值数据），且**自身未实现 `Drop`**。

`Copy` 与 `Drop` **互斥，但非非此即彼**——所有自定义 `struct` 的**默认状态**就是既无 `Copy` 也无 `Drop`：

| `Copy` | `Drop` | 合法性 | 典型例子与运行期行为 |
|---|---|---|---|
| ❌ | ❌ | ✅ **合法（默认）** | `struct Buffer([u8; 65536]);`、`struct Token(u64);` —— 走 Move，离开作用域随栈帧回收，零析构代码（若内部含 `String` 等字段，编译器会自动生成 Drop Glue 释放字段，同样不可 `Copy`） |
| ✅ | ❌ | ✅ 合法 | `i32`、`&T`、`#[derive(Copy, Clone)] struct Point` —— 按位 Copy，旧变量继续有效 |
| ❌ | ✅ | ✅ 合法 | `String`、`Vec<T>`、`File`、`MutexGuard` —— 走 Move，离开作用域自动执行 `Drop` |
| ✅ | ✅ | ❌ **禁止（`E0184`）** | 静默复制 + 自动析构必然导致同一资源被释放两次（Double Free） |

### 4. 局部移出（Partial Move）

把结构体的某个非 `Copy` 字段移走后，**整个结构体不能再整体使用**，但未移走的其余字段仍可单独访问；离开作用域时编译器会自动只对尚未移走的字段执行 `Drop`：

```rust
struct Packet { id: u64, payload: String }

let pkt = Packet { id: 1, payload: String::from("data") };
let body = pkt.payload; // 仅移走 payload
println!("{}", pkt.id); // OK：id 未被移走
// println!("{}", pkt.payload); // error[E0382]: payload 已被移走
// consume(pkt);                // error[E0382]: pkt 已被部分移走，不可整体使用
```

---

## 四、确定性清理：`Drop`、`std::mem::drop` 与 `ManuallyDrop`

### 1. 销毁顺序与 `impl Drop` 的真实工程边界

两条固定的销毁顺序规则：
- **同一作用域的局部变量**：按声明**逆序（LIFO）**销毁（后创建的可能依赖先创建的）。
- **结构体的多个字段**：先执行结构体自身的 `Drop::drop`，再按字段在源码中的**声明正序**依次销毁各字段。

**日常业务需要手写 `impl Drop` 吗？** 95% 的业务结构体不需要（组合标准库类型会自动级联清理）。手写 `impl Drop` 主要集中在**基础设施与 RAII 守卫（Scope Guard）**，确保无论正常返回、`?` 早退还是中途 `panic!`，清理动作都 100% 执行：

- **数据库事务自动回滚**：未调 `tx.commit()` 而提前退出时，`Drop` 自动发 `ROLLBACK`。
- **临时测试目录清理**：如 `tempfile::TempDir`，哪怕测试断言崩溃也能删净目录。
- **耗时打点 / 并发计数守卫**：进入请求 `+1`，离开作用域无论从哪个分支退出都统一 `-1` 或上报指标。
- **封装底层 OS / FFI 资源**：给 C 指针、文件描述符或 GPU Buffer 包一层，在 `Drop` 里调 `free` / `close`。

> **工程黄金法则**：`Drop::drop(&mut self)` **不能返回 `Result` 报错**，也**不能是 `async`**。因此有失败可能或需要异步收尾的资源，应当提供显式的 `close(self) -> Result<()>` / `commit(self)` 走主路径，把 `Drop` 作为防泄漏的**兜底防线**。

### 2. 提前释放：为什么禁止 `x.drop()`，而 `drop(x)` 不会双重释放？

标准库禁止直接调用 `x.drop()`（报 `E0040`），因为 `Drop::drop(&mut self)` 只是**可变借用**——函数末尾编译器查账发现 `x` 依然有效，会再插一次清理，造成 Double Free。

合法做法是调用 prelude 中的自由函数 `drop(x)`（`std::mem::drop`），其标准库源码只有一行空函数：

```rust
pub fn drop<T>(_x: T) {} // 按值接管所有权（Move），函数立刻结束触发唯一一次释放
```

**为什么不会双重释放？** `drop(x)` 把 `x` **Move** 进空函数后，`_x` 立刻离开空函数作用域完成唯一一次清理；同时外层的 `x` 在编译器账本里已被标为“已作废”，走到外层 `}` 时编译器直接跳过，**不会**再插入释放指令。（注意：对 `Copy` 类型调 `drop(x)` 无效，仅拷贝一份丢进空函数。）

**3 个高频实战场景**：

```rust
// 场景 1：提前释放互斥锁，缩小临界区（不等后面 200ms 网络 I/O 跑完）
{
    let mut map = state.lock().unwrap();
    map.insert("hits".into(), 42);
    drop(map); // 立刻解锁，其他线程马上可进入
    send_http_notification();
}

// 场景 2：关闭 Channel 原始发送端，防止接收端死锁
// （mpsc 只有所有 tx 销毁后，for msg in rx 循环才会结束）
for i in 0..3 {
    let tx_clone = tx.clone();
    std::thread::spawn(move || { tx_clone.send(i).unwrap(); });
}
drop(tx); // 销毁主线程手里原始的 tx，否则下面循环永不结束
for msg in rx { println!("{msg}"); }

// 场景 3：长函数中提前归还大块堆内存，削减峰值占用
let raw_bytes: Vec<u8> = std::fs::read("huge_500mb.bin").unwrap();
let summary = parse_summary(&raw_bytes);
drop(raw_bytes); // 立刻释放 500MB，再跑下一步重内存计算
run_heavy_model(summary);
```

### 3. 抑制自动 Drop：`ManuallyDrop<T>` 与 `mem::forget`

极少数底层场景（如 FFI 把所有权交给 C 代码、自定义容器手动控制析构顺序）需要阻止编译器自动运行 `Drop`：

- **`std::mem::ManuallyDrop<T>`**：零开销包装器，跳过自动 `Drop`（后续可在 `unsafe` 中按需手动 `ManuallyDrop::drop` 或 `take`）。
- **`std::mem::forget(val)`**：消费值但不运行其 `Drop`（安全函数，因为 Rust 认为**内存泄漏是安全的，不构成 UB**——详见 [4.3 智能指针](/rust/04-memory/03-smart-pointers) 的循环引用）。

---

## 五、高频编译报错速查

- **`E0382`（使用已 Move 的值）**：变量赋值、传参或局部移出后继续访问 → 若只需只读/修改，改为传借用 `&T` / `&mut T`（见 [4.2 借用与切片](/rust/04-memory/02-borrowing)）；确需两份独立数据再显式 `.clone()`。
- **`E0040`（显式调用析构方法 `x.drop()`）**：禁止直接调 `Drop::drop` → 改为调用 `drop(x)`（`std::mem::drop`）。
- **`E0184`（同时实现 `Copy` 和 `Drop`）**：类型或其字段实现了 `Drop`，不能再派生 `Copy` → 移除 `Copy`，改用 `Clone` 或借用传递。
