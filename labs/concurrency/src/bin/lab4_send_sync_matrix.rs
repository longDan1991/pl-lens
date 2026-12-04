use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

// 编译期静态体检工具：只要类型不满足 Send / Sync，直接触发 E0277
fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}

fn main() {
    println!("=== Lab 4: Send / Sync 编译期边界体检 ===");

    // 1. 常规拥有型数据：默认 Send + Sync
    assert_send::<i32>();
    assert_sync::<i32>();
    assert_send::<String>();
    assert_sync::<String>();

    // 2. RefCell / Cell：可以整体 Move 到另一线程（Send），
    //    但绝不能多线程同时借用（!Sync，因为内部借用计数非原子）
    assert_send::<Cell<i32>>();
    assert_send::<RefCell<Vec<i32>>>();

    // 3. Mutex<T> 的神奇之处：只要 T: Send，Mutex<T> 就是 Sync！
    //    互斥锁保证了同一时刻只有一个线程能访问内部的 T
    assert_send::<Mutex<RefCell<i32>>>();
    assert_sync::<Mutex<RefCell<i32>>>();

    // 4. 多线程共享标准组合：Arc<Mutex<T>> / Arc<RwLock<T>>
    assert_send::<Arc<Mutex<Vec<i32>>>>();
    assert_sync::<Arc<Mutex<Vec<i32>>>>();
    assert_send::<Arc<RwLock<String>>>();
    assert_sync::<Arc<RwLock<String>>>();

    // ============================================================
    // 以下 4 行均为典型非法跨线程类型，取消任意一行注释即可触发 E0277：
    // ============================================================
    // assert_send::<Rc<String>>();            // ❌ Rc 非原子计数：!Send 且 !Sync
    // assert_sync::<RefCell<i32>>();          // ❌ RefCell 非原子借用计数：!Sync
    // assert_send::<MutexGuard<'_, i32>>();   // ❌ OS 互斥锁要求“谁加锁谁解锁”：!Send
    // assert_send::<*const i32>();            // ❌ 裸指针无安全保证：!Send 且 !Sync
    let _keep_imports: Option<(Rc<i32>, MutexGuard<'_, i32>)> = None;

    println!("  所有合法并发类型均通过编译期 Send / Sync 静态断言！");
    println!("  提示：取消本文件底部 4 行注释，可亲眼看到编译器 E0277 精准拦截。");
}
