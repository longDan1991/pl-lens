use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::sync::Mutex as AsyncMutex;

// ============================================================
// 坑 1：同步阻塞操作饿死异步工作线程 vs spawn_blocking 隔离
// ============================================================
fn demo_blocking_starvation() {
    println!("=== Pitfall 1: 同步阻塞饿死心跳任务 vs spawn_blocking ===");

    // 刻意用单线程运行时放大并发饥饿现象
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();

    rt.block_on(async {
        // A. 反例：直接在异步任务里调 std::thread::sleep(120ms)
        let ticks_bad = Arc::new(AtomicUsize::new(0));
        let t1 = Arc::clone(&ticks_bad);
        let heartbeat = tokio::spawn(async move {
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_millis(30)).await;
                t1.fetch_add(1, Ordering::Relaxed);
            }
        });

        let bad_blocker = tokio::spawn(async {
            // 💥 堵死整个异步工作线程 120ms，心跳任务一次都跑不了
            std::thread::sleep(Duration::from_millis(120));
        });
        let start = Instant::now();
        bad_blocker.await.unwrap();
        println!(
            "  [反例] std::thread::sleep 结束后 ({}ms)，期间心跳次数 = {}（被彻底饿死！）",
            start.elapsed().as_millis(),
            ticks_bad.load(Ordering::Relaxed)
        );
        heartbeat.await.unwrap();

        // B. 正解：把阻塞操作隔离到 spawn_blocking 专用线程池
        let ticks_ok = Arc::new(AtomicUsize::new(0));
        let t2 = Arc::clone(&ticks_ok);
        let heartbeat2 = tokio::spawn(async move {
            for _ in 0..4 {
                tokio::time::sleep(Duration::from_millis(30)).await;
                t2.fetch_add(1, Ordering::Relaxed);
            }
        });

        let start = Instant::now();
        tokio::task::spawn_blocking(|| {
            std::thread::sleep(Duration::from_millis(120));
        })
        .await
        .unwrap();
        println!(
            "  [正解] spawn_blocking 结束后 ({}ms)，期间心跳次数 = {}（流畅并发！）\n",
            start.elapsed().as_millis(),
            ticks_ok.load(Ordering::Relaxed)
        );
        heartbeat2.await.unwrap();
    });
}

// ============================================================
// 坑 2：跨 .await 持有 std::sync::MutexGuard 撞 E0277（!Send）
// ============================================================

// ❌ 反例（取消注释会在 tokio::spawn 处触发 E0277: MutexGuard is not Send）：
// async fn bad_hold_std_lock(shared: Arc<StdMutex<Vec<i32>>>) {
//     let mut guard = shared.lock().unwrap();
//     guard.push(1);
//     tokio::time::sleep(Duration::from_millis(10)).await; // guard 跨 .await 存活！
//     guard.push(2);
// }

async fn demo_mutex_across_await() {
    println!("=== Pitfall 2: 跨 .await 持锁的两种正解 ===");

    // 正解 A（95% 首选）：继续用 std::sync::Mutex，用 {} 在 .await 前释放守卫
    let std_shared = Arc::new(StdMutex::new(Vec::<i32>::new()));
    let s1 = Arc::clone(&std_shared);
    tokio::spawn(async move {
        {
            let mut g = s1.lock().unwrap();
            g.push(1);
        } // 👈 MutexGuard 在此 Drop，不进入状态机，满足 Send
        tokio::time::sleep(Duration::from_millis(10)).await;
        s1.lock().unwrap().push(2);
    })
    .await
    .unwrap();
    println!("  [正解 A] std::sync::Mutex 缩短作用域: {:?}", std_shared.lock().unwrap());

    // 正解 B（5% 确需跨 .await 持锁）：换 tokio::sync::Mutex
    let async_shared = Arc::new(AsyncMutex::new(Vec::<i32>::new()));
    let s2 = Arc::clone(&async_shared);
    tokio::spawn(async move {
        let mut g = s2.lock().await;
        g.push(10);
        tokio::time::sleep(Duration::from_millis(10)).await; // ✅ 守卫为 Send 且不阻塞 OS 线程
        g.push(20);
    })
    .await
    .unwrap();
    println!("  [正解 B] tokio::sync::Mutex 跨 await: {:?}\n", async_shared.lock().await);
}

// ============================================================
// 坑 3：select! 取消 = 直接 Drop Future（验证取消安全与 pin! 复用）
// ============================================================
struct TrackedFuture {
    name: &'static str,
    sleep: Pin<Box<tokio::time::Sleep>>,
    finished: bool,
}

impl TrackedFuture {
    fn new(name: &'static str, ms: u64) -> Self {
        Self {
            name,
            sleep: Box::pin(tokio::time::sleep(Duration::from_millis(ms))),
            finished: false,
        }
    }
}

impl Future for TrackedFuture {
    type Output = &'static str;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        match self.sleep.as_mut().poll(cx) {
            Poll::Pending => Poll::Pending,
            Poll::Ready(()) => {
                self.finished = true;
                Poll::Ready(self.name)
            }
        }
    }
}

impl Drop for TrackedFuture {
    fn drop(&mut self) {
        if !self.finished {
            println!("  [Drop 日志] {} 在未完成时被 select! 直接取消丢弃！", self.name);
        }
    }
}

async fn demo_select_cancellation() {
    println!("=== Pitfall 3: select! 取消即 Drop，以及 pin! 复用避免丢进度 ===");

    // A. 超时取消：慢分支输掉后当场 Drop
    tokio::select! {
        res = TrackedFuture::new("慢请求(200ms)", 200) => println!("  收到: {res}"),
        _ = tokio::time::sleep(Duration::from_millis(30)) => println!("  30ms 超时触发！"),
    }

    // B. 安全复用：把 Future 挪到 loop 外 pin! 住，定时器触发不会 Drop 重建它
    let slow_op = TrackedFuture::new("长任务(80ms)", 80);
    tokio::pin!(slow_op);
    let mut tick = tokio::time::interval(Duration::from_millis(30));
    tick.tick().await; // 消费 0ms 首次 tick

    loop {
        tokio::select! {
            res = &mut slow_op => {
                println!("  [pin! 复用] {} 完整跑完，中途未被丢弃！\n", res);
                break;
            }
            _ = tick.tick() => {
                println!("  [pin! 复用] 心跳触发，继续复用同一个 slow_op...");
            }
        }
    }
}

// ============================================================
// 坑 4：Future 是惰性的——不 .await 一行都不执行
// ============================================================
async fn demo_lazy_future() {
    println!("=== Pitfall 4: Pull 模型惰性求值 ===");
    let fut = async {
        println!("  [Lazy] 只有被 .await 时才会打印这一行！");
        42
    };
    println!("  已创建 fut（注意上方没有任何输出）");
    let val = fut.await;
    println!("  await 拿到结果: {val}");
}

fn main() {
    demo_blocking_starvation();

    let rt = tokio::runtime::Runtime::new().unwrap();
    rt.block_on(async {
        demo_mutex_across_await().await;
        demo_select_cancellation().await;
        demo_lazy_future().await;
    });
}
