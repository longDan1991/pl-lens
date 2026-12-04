use std::cell::RefCell;
use std::collections::HashMap;
use std::panic;

// ============================================================
// 场景 1-A：外部 Trait 契约锁死了 `&self`，但测试 Mock 必须记录调用历史
// ============================================================

trait Messenger {
    // 业务接口只读语义：发消息不应该要求调用方持有 `&mut self`
    fn send(&self, msg: &str);
}

struct LimitTracker<'a, T: Messenger> {
    messenger: &'a T,
    value: usize,
    max: usize,
}

impl<'a, T: Messenger> LimitTracker<'a, T> {
    fn new(messenger: &'a T, max: usize) -> Self {
        Self {
            messenger,
            value: 0,
            max,
        }
    }

    fn set_value(&mut self, value: usize) {
        self.value = value;
        let ratio = self.value as f64 / self.max as f64;
        if ratio >= 1.0 {
            self.messenger.send("Error: You are over your quota!");
        } else if ratio >= 0.9 {
            self.messenger.send("Urgent: You've used up over 90% of your quota!");
        }
    }
}

// 反例（取消注释会触发 E0596）：
// struct BrokenMock { sent: Vec<String> }
// impl Messenger for BrokenMock {
//     fn send(&self, msg: &str) {
//         self.sent.push(msg.to_string()); // ❌ E0596: cannot borrow `self.sent` as mutable, as it is behind a `&` reference
//     }
// }

struct MockMessenger {
    sent: RefCell<Vec<String>>, // 内部可变性：对外保持 `&self`，对内运行期检查独占写
}

impl MockMessenger {
    fn new() -> Self {
        Self {
            sent: RefCell::new(vec![]),
        }
    }
}

impl Messenger for MockMessenger {
    fn send(&self, msg: &str) {
        self.sent.borrow_mut().push(msg.to_string());
    }
}

fn demo_mock_messenger() {
    println!("=== Lab 1-A: Trait 锁死 `&self` 的测试 Mock ===");
    let mock = MockMessenger::new();
    let mut tracker = LimitTracker::new(&mock, 100);
    tracker.set_value(95);
    tracker.set_value(105);
    println!("  Mock 捕获到的消息: {:?}\n", mock.sent.borrow());
}

// ============================================================
// 场景 1-B：只读查询接口内部做惰性缓存（Lazy Cache）
// ============================================================

struct PricingService {
    cache: RefCell<HashMap<String, u32>>,
}

impl PricingService {
    fn new() -> Self {
        Self {
            cache: RefCell::new(HashMap::new()),
        }
    }

    // 对调用方而言“查价格”是纯只读操作（&self），不应强迫调用方变成 `&mut self`
    fn get_price(&self, sku: &str) -> u32 {
        if let Some(&cached) = self.cache.borrow().get(sku) {
            println!("  [Cache HIT ] {sku} -> {cached}");
            return cached;
        }
        // 模拟昂贵计算/远程查询
        let computed = (sku.len() as u32) * 100;
        println!("  [Cache MISS] {sku} -> 计算得到 {computed} 并写入缓存");
        self.cache.borrow_mut().insert(sku.to_string(), computed);
        computed
    }
}

fn demo_lazy_cache() {
    println!("=== Lab 1-B: 只读接口 `&self` 内部的惰性缓存 ===");
    let svc = PricingService::new(); // 注意：连 `mut` 都不需要
    svc.get_price("keyboard");
    svc.get_price("keyboard");
    println!();
}

// ============================================================
// 场景 1-C：RefCell 的代价——违反借用规则从“编译报错”推迟到“运行期 panic”
// ============================================================

fn demo_runtime_borrow_check() {
    println!("=== Lab 1-C: 运行期借用冲突（panic vs try_borrow_mut）===");

    // 1. 故意在持有不可变借用期间申请可变借用 -> 运行期 panic
    let result = panic::catch_unwind(|| {
        let data = RefCell::new(vec![1, 2, 3]);
        let _read_guard = data.borrow(); // 活跃读借用尚未释放
        let _write_guard = data.borrow_mut(); // 💥 运行期 panic: already borrowed
    });
    println!("  同时 borrow + borrow_mut 结果: is_err = {}", result.is_err());

    // 2. 工程安全写法：不确定是否重入时，用非 panic 的 try_borrow_mut()
    let data = RefCell::new(vec![1, 2, 3]);
    let read_guard = data.borrow();
    match data.try_borrow_mut() {
        Ok(mut v) => v.push(4),
        Err(e) => println!("  try_borrow_mut 安全拦截冲突: {e}"),
    }
    drop(read_guard); // 显式缩短守卫作用域后，可变借用立刻恢复可用
    data.borrow_mut().push(4);
    println!("  drop 读守卫后写入成功: {:?}", data.borrow());
}

fn main() {
    demo_mock_messenger();
    demo_lazy_cache();
    demo_runtime_borrow_check();
}
