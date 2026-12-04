use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

// ============================================================
// Lab 2: 多生产者 + 有界背压（sync_channel）+ 优雅停机
// ============================================================
fn main() {
    println!("=== Lab 2: mpsc::sync_channel 有界背压与优雅停机 ===");
    let start = Instant::now();

    // 容量为 2 的有界通道：队列满时 send() 阻塞生产者，防止内存无限膨胀（对比无界 channel()）
    let (tx, rx) = mpsc::sync_channel::<String>(2);

    let mut producers = Vec::new();
    for producer_id in 0..2 {
        let tx_clone = tx.clone();
        producers.push(thread::spawn(move || {
            for seq in 0..3 {
                let job = format!("P{producer_id}-job-{seq}");
                // send 转移所有权（Move）：发出后本线程再也无法修改 job，杜绝数据竞争
                tx_clone.send(job).expect("receiver dropped");
                // println!("{job}"); // ❌ E0382: use of moved value `job`
                println!(
                    "  [{:>3}ms] Producer {producer_id} 已入队 seq={seq}",
                    start.elapsed().as_millis()
                );
            }
        }));
    }

    // 关键一步：主线程必须显式 drop 原始 tx！
    // 否则即使所有子线程退出，通道仍有 1 个存活发送端，下方 for 循环会永久阻塞。
    drop(tx);

    // 消费端故意放慢速度，制造背压（观察上方入队时间戳会被拖慢）
    let mut processed = 0;
    for job in rx {
        thread::sleep(Duration::from_millis(25));
        processed += 1;
        println!(
            "  [{:>3}ms] Consumer 处理完成: {job}",
            start.elapsed().as_millis()
        );
    }

    for h in producers {
        h.join().expect("producer panicked");
    }
    println!("  所有发送端已关闭，消费端优雅退出（共处理 {processed} 条任务）");
    assert_eq!(processed, 6);
}
