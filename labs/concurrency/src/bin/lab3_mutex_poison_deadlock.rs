use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

// ============================================================
// 3-A: Arc<Mutex<T>> vs Arc<AtomicUsize> 并发累加
// ============================================================
fn demo_mutex_vs_atomic() {
    println!("=== Lab 3-A: Arc<Mutex<usize>> vs Arc<AtomicUsize> ===");
    let mutex_counter = Arc::new(Mutex::new(0usize));
    let atomic_counter = Arc::new(AtomicUsize::new(0));

    let mut handles = Vec::new();
    for _ in 0..4 {
        let m = Arc::clone(&mutex_counter);
        let a = Arc::clone(&atomic_counter);
        handles.push(thread::spawn(move || {
            for _ in 0..10_000 {
                // 临界区极短：语句结束 MutexGuard 立刻 Drop 自动解锁
                *m.lock().unwrap() += 1;
                // 纯计数无需加锁：CPU 原子指令直接完成
                a.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }

    for h in handles {
        h.join().unwrap();
    }

    let m_val = *mutex_counter.lock().unwrap();
    let a_val = atomic_counter.load(Ordering::Relaxed);
    println!("  Mutex 结果 = {m_val}, Atomic 结果 = {a_val}\n");
    assert_eq!(m_val, 40_000);
    assert_eq!(a_val, 40_000);
}

// ============================================================
// 3-B: 锁中毒（Lock Poisoning）复现与受控恢复
// 当线程持有 MutexGuard 时 panic，Mutex 会标记为 poisoned，
// 防止其他线程在不知情的情况下读到“改了一半”的脏状态。
// ============================================================
fn demo_lock_poisoning() {
    println!("=== Lab 3-B: 锁中毒（PoisonError）复现与恢复 ===");
    let shared = Arc::new(Mutex::new(vec![1, 2]));
    let worker_ref = Arc::clone(&shared);

    let handle = thread::spawn(move || {
        let mut guard = worker_ref.lock().unwrap();
        guard.push(3); // 改到一半发生 panic
        panic!("模拟持锁期间业务崩溃");
    });
    assert!(handle.join().is_err());

    match shared.lock() {
        Ok(guard) => println!("  正常拿到锁: {:?}", *guard),
        Err(poisoned) => {
            println!("  捕获 PoisonError：前一个持锁线程曾崩溃！");
            // 若确认数据不变量仍可修复，可通过 into_inner() 取回守卫
            let mut guard = poisoned.into_inner();
            println!("  恢复现场看到的数据: {:?}（按需清理或回滚）", *guard);
            guard.clear();
        }
    }
    println!();
}

// ============================================================
// 3-C: 双锁 AB-BA 死锁规避（按固定全局序加锁）
// Rust 编译期防数据竞争，但不会阻止逻辑死锁；
// 经典规避手段：总是先锁 id 较小的账户，再锁 id 较大的账户。
// ============================================================
struct Account {
    id: u64,
    balance: Mutex<i64>,
}

// 反例：不按顺序加锁（先锁 from 再锁 to）会导致 AB-BA 死锁：
// t1 执行 A->B（先占 A 等 B），同时 t2 执行 B->A（先占 B 等 A）-> 永久卡死
// fn transfer_deadlock(from: &Account, to: &Account, amount: i64) {
//     let mut g_from = from.balance.lock().unwrap();
//     let mut g_to = to.balance.lock().unwrap();
//     *g_from -= amount;
//     *g_to += amount;
// }

fn transfer(from: &Account, to: &Account, amount: i64) {
    if from.id == to.id {
        return;
    }
    // 固定加锁顺序：永远先锁 id 小的，彻底消除循环等待
    let (first, second) = if from.id < to.id {
        (from, to)
    } else {
        (to, from)
    };

    let mut g1 = first.balance.lock().unwrap();
    let mut g2 = second.balance.lock().unwrap();

    if from.id < to.id {
        *g1 -= amount;
        *g2 += amount;
    } else {
        *g2 -= amount;
        *g1 += amount;
    }
}

fn demo_ordered_locking() {
    println!("=== Lab 3-C: 固定加锁顺序规避 AB-BA 死锁 ===");
    let acc_a = Arc::new(Account { id: 1, balance: Mutex::new(1000) });
    let acc_b = Arc::new(Account { id: 2, balance: Mutex::new(1000) });

    let (a1, b1) = (Arc::clone(&acc_a), Arc::clone(&acc_b));
    let t1 = thread::spawn(move || {
        for _ in 0..5_000 {
            transfer(&a1, &b1, 1);
        }
    });

    let (a2, b2) = (Arc::clone(&acc_a), Arc::clone(&acc_b));
    let t2 = thread::spawn(move || {
        for _ in 0..5_000 {
            transfer(&b2, &a2, 1);
        }
    });

    t1.join().unwrap();
    t2.join().unwrap();

    let bal_a = *acc_a.balance.lock().unwrap();
    let bal_b = *acc_b.balance.lock().unwrap();
    println!("  双向并发转账 5000 次完成（无死锁）: A={bal_a}, B={bal_b}, 总额={}", bal_a + bal_b);
    assert_eq!(bal_a, 1000);
    assert_eq!(bal_b, 1000);
}

fn main() {
    demo_mutex_vs_atomic();
    demo_lock_poisoning();
    demo_ordered_locking();
}
