use std::time::Duration;
use tokio::sync::{mpsc, oneshot, watch};
use tokio_stream::wrappers::ReceiverStream;
use tokio_stream::StreamExt;

// ============================================================
// Lab 4: 异步通道（mpsc + oneshot + watch）+ Stream 流式消费 + 优雅停机
// ============================================================

enum Command {
    Double { val: i32, reply: oneshot::Sender<i32> },
}

async fn demo_actor_oneshot() {
    println!("=== Lab 4-A: mpsc + oneshot（Actor 请求-响应模式）===");
    let (tx, mut rx) = mpsc::channel::<Command>(8);

    let actor = tokio::spawn(async move {
        while let Some(cmd) = rx.recv().await {
            match cmd {
                Command::Double { val, reply } => {
                    let _ = reply.send(val * 2);
                }
            }
        }
        println!("  [Actor] 所有 tx 已关闭，干净退出");
    });

    for n in [7, 21] {
        let (reply_tx, reply_rx) = oneshot::channel();
        tx.send(Command::Double { val: n, reply: reply_tx }).await.unwrap();
        let ans = reply_rx.await.unwrap();
        println!("  请求 Double({n}) -> 收到响应: {ans}");
    }
    drop(tx); // 关闭通道，通知 Actor 退出
    actor.await.unwrap();
    println!();
}

async fn demo_stream_processing() {
    println!("=== Lab 4-B: StreamExt 流式管道（异步版 Iterator）===");
    let (tx, rx) = mpsc::channel::<i32>(4);

    tokio::spawn(async move {
        for i in 1..=6 {
            tx.send(i).await.unwrap();
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    });

    // 把 mpsc::Receiver 包装成 Stream，直接链式 filter / map
    let mut stream = ReceiverStream::new(rx)
        .filter(|x| x % 2 == 0)
        .map(|x| x * 100);

    let mut out = Vec::new();
    while let Some(v) = stream.next().await {
        println!("  [Stream] 消费到元素: {v}");
        out.push(v);
    }
    assert_eq!(out, vec![200, 400, 600]);
    println!();
}

async fn demo_watch_graceful_shutdown() {
    println!("=== Lab 4-C: watch 通道广播优雅停机信号 ===");
    let (stop_tx, stop_rx) = watch::channel(false);

    let mut workers = Vec::new();
    for id in 1..=2 {
        let mut rx = stop_rx.clone();
        workers.push(tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(35));
            loop {
                tokio::select! {
                    _ = tick.tick() => println!("  [Worker {id}] 正常心跳工作中..."),
                    _ = rx.changed() => {
                        if *rx.borrow() {
                            println!("  [Worker {id}] 收到停机信号，保存现场后优雅退出");
                            break;
                        }
                    }
                }
            }
        }));
    }

    tokio::time::sleep(Duration::from_millis(85)).await;
    println!("  [Main] 发送全局停机信号...");
    stop_tx.send(true).unwrap();

    for w in workers {
        w.await.unwrap();
    }
    println!("  [Main] 所有后台任务均已干净收尾");
}

#[tokio::main]
async fn main() {
    demo_actor_oneshot().await;
    demo_stream_processing().await;
    demo_watch_graceful_shutdown().await;
}
