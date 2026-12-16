use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::timeout;

// ============================================================
// Lab 3: 生产/面试最高频——高并发聚合：限流（Semaphore）+ 超时降级（timeout）+ JoinSet
// 场景：并发请求 12 个下游接口，最多同时放行 4 个，单请求超过 150ms 自动降级
// ============================================================

async fn fetch_downstream(id: usize) -> String {
    // 模拟 3 的倍数节点响应慢（260ms），其余快速响应（50ms）
    let latency = if id % 3 == 0 { 260 } else { 50 };
    tokio::time::sleep(Duration::from_millis(latency)).await;
    format!("node-{id}:ok({latency}ms)")
}

#[tokio::main]
async fn main() {
    println!("=== Lab 3: 高并发聚合（Semaphore 限流=4 + timeout=150ms 降级）===");
    let start = Instant::now();

    let max_concurrency = 4;
    let sem = Arc::new(Semaphore::new(max_concurrency));
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));

    let mut set = JoinSet::new();
    for id in 1..=12 {
        let sem = Arc::clone(&sem);
        let active = Arc::clone(&active);
        let peak = Arc::clone(&peak);

        set.spawn(async move {
            // 1. 异步获取许可：满 4 个时仅挂起当前 Future，不阻塞 OS 线程
            let _permit = sem.acquire_owned().await.unwrap();

            let cur = active.fetch_add(1, Ordering::SeqCst) + 1;
            peak.fetch_max(cur, Ordering::SeqCst);

            // 2. 单请求超时控制与快速降级（超时时自动 Drop fetch_downstream Future）
            let res = match timeout(Duration::from_millis(150), fetch_downstream(id)).await {
                Ok(v) => Ok(v),
                Err(_) => Err(format!("node-{id}:fallback(timeout)")),
            };

            active.fetch_sub(1, Ordering::SeqCst);
            res
            // _permit 离开作用域自动 Drop 归还许可，唤醒下一个等待任务
        });
    }

    let mut ok_cnt = 0;
    let mut fallback_cnt = 0;
    while let Some(joined) = set.join_next().await {
        match joined.unwrap() {
            Ok(msg) => {
                ok_cnt += 1;
                println!("  [OK  ] {msg}");
            }
            Err(msg) => {
                fallback_cnt += 1;
                println!("  [降级] {msg}");
            }
        }
    }

    let max_seen = peak.load(Ordering::SeqCst);
    println!(
        "  聚合完成: 成功={ok_cnt}, 超时降级={fallback_cnt}, 观测峰值并发={max_seen}/{max_concurrency}, 总耗时={}ms",
        start.elapsed().as_millis()
    );
    assert!(max_seen <= max_concurrency);
    assert_eq!(ok_cnt, 8);
    assert_eq!(fallback_cnt, 4);
}
