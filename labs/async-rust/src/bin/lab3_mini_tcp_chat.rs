use std::net::SocketAddr;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{broadcast, watch};

// ============================================================
// Lab 5: 综合实战 / 面试手撕——迷你高并发 TCP 广播服务器
// 涵盖：TcpListener、tokio::spawn、into_split、broadcast、watch 优雅停机
// ============================================================

async fn handle_client(
    stream: TcpStream,
    peer: SocketAddr,
    tx: broadcast::Sender<(SocketAddr, String)>,
    mut stop_rx: watch::Receiver<bool>,
) {
    let mut rx = tx.subscribe();
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();

    loop {
        tokio::select! {
            // 1. 读取该客户端发来的一行消息并广播
            res = lines.next_line() => match res {
                Ok(Some(line)) => {
                    let _ = tx.send((peer, line));
                }
                _ => break, // 对端关闭连接或出错
            },
            // 2. 收到其他客户端的广播，转发给自己
            res = rx.recv() => match res {
                Ok((from, msg)) if from != peer => {
                    let payload = format!("[from {from}] {msg}\n");
                    if writer.write_all(payload.as_bytes()).await.is_err() {
                        break;
                    }
                }
                Ok(_) => {} // 忽略自己发的消息
                Err(_) => break,
            },
            // 3. 收到服务端停机信号，主动断开连接
            _ = stop_rx.changed() => {
                if *stop_rx.borrow() {
                    break;
                }
            }
        }
    }
}

#[tokio::main]
async fn main() {
    println!("=== Lab 5: 迷你高并发 TCP 广播服务器（自包含端到端验证）===");

    // 绑定 127.0.0.1:0 让 OS 自动分配空闲端口
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    println!("  [Server] 已启动监听: {addr}");

    let (tx, _rx) = broadcast::channel::<(SocketAddr, String)>(32);
    let (stop_tx, stop_rx) = watch::channel(false);

    // 启动服务器主 accept 循环
    let server_tx = tx.clone();
    let mut server_stop = stop_rx.clone();
    let server_handle = tokio::spawn(async move {
        loop {
            tokio::select! {
                Ok((stream, peer)) = listener.accept() => {
                    println!("  [Server] 接纳新连接: {peer}");
                    tokio::spawn(handle_client(
                        stream,
                        peer,
                        server_tx.clone(),
                        server_stop.clone(),
                    ));
                }
                _ = server_stop.changed() => {
                    if *server_stop.borrow() {
                        println!("  [Server] 收到停机信号，停止 accept");
                        break;
                    }
                }
            }
        }
    });

    // 模拟 2 个真实 TCP 客户端接入并互发消息
    let mut alice = TcpStream::connect(addr).await.unwrap();
    let bob = TcpStream::connect(addr).await.unwrap();
    let mut bob_lines = BufReader::new(bob).lines();

    // 等待两个连接完成 subscribe
    tokio::time::sleep(Duration::from_millis(30)).await;

    alice.write_all(b"hello from alice!\n").await.unwrap();
    let received = bob_lines.next_line().await.unwrap().unwrap();
    println!("  [Client Bob] 收到广播: {received}");
    assert!(received.contains("hello from alice!"));

    // 发送优雅停机信号并等待服务退出
    stop_tx.send(true).unwrap();
    server_handle.await.unwrap();
    println!("  [Done] TCP 广播与优雅停机验证通过");
}
