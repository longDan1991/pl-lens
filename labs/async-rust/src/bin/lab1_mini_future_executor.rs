use std::future::Future;
use std::pin::Pin;
use std::sync::{mpsc, Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread;
use std::time::Duration;

// ============================================================
// Lab 1: 手写极简 TimerFuture + 40 行 Executor（零外部依赖，彻底打破异步黑盒）
// 面试高频：Future::poll、Waker 唤醒闭环、Executor 就绪队列
// ============================================================

struct SharedState {
    completed: bool,
    waker: Option<Waker>,
}

struct TimerFuture {
    shared: Arc<Mutex<SharedState>>,
    poll_count: usize,
}

impl TimerFuture {
    fn new(duration: Duration) -> Self {
        let shared = Arc::new(Mutex::new(SharedState {
            completed: false,
            waker: None,
        }));

        // 模拟底层 Reactor（如 epoll / 时间轮）：后台等待时间到后触发 Waker
        let thread_shared = Arc::clone(&shared);
        thread::spawn(move || {
            thread::sleep(duration);
            let mut state = thread_shared.lock().unwrap();
            state.completed = true;
            if let Some(waker) = state.waker.take() {
                println!("  [Reactor 后台] 时间到 -> 调用 waker.wake() 将任务塞回就绪队列");
                waker.wake();
            }
        });

        Self { shared, poll_count: 0 }
    }
}

impl Future for TimerFuture {
    type Output = &'static str;

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.poll_count += 1;
        let mut state = self.shared.lock().unwrap();
        if state.completed {
            println!("  [TimerFuture::poll #{}] 已完成 -> 返回 Poll::Ready", self.poll_count);
            Poll::Ready("定时器响了!")
        } else {
            // 核心契约：返回 Pending 前必须保存最新 Waker，否则任务永久沉睡
            state.waker = Some(cx.waker().clone());
            println!("  [TimerFuture::poll #{}] 未就绪 -> 登记 Waker 并返回 Poll::Pending", self.poll_count);
            Poll::Pending
        }
    }
}

// 极简 Task：实现 std::task::Wake（零 unsafe 生成 Waker）
struct MiniTask {
    future: Mutex<Option<Pin<Box<dyn Future<Output = ()> + Send>>>>,
    ready_tx: mpsc::Sender<Arc<MiniTask>>,
}

impl Wake for MiniTask {
    fn wake(self: Arc<Self>) {
        // wake 的本质：把当前任务重新推回 Executor 就绪队列
        let _ = self.ready_tx.send(Arc::clone(&self));
    }
}

fn mini_block_on(fut: impl Future<Output = ()> + Send + 'static) {
    let (ready_tx, ready_rx) = mpsc::channel::<Arc<MiniTask>>();
    let task = Arc::new(MiniTask {
        future: Mutex::new(Some(Box::pin(fut))),
        ready_tx,
    });

    // 1. 点火：把初始停在 Start 状态的任务推进就绪队列
    task.clone().wake();

    // 2. Executor 主循环：无任务时在 ready_rx.recv() 挂起休眠（0% CPU）
    while let Ok(task) = ready_rx.recv() {
        let mut slot = task.future.lock().unwrap();
        if let Some(mut fut) = slot.take() {
            let waker = Waker::from(Arc::clone(&task));
            let mut cx = Context::from_waker(&waker);
            match fut.as_mut().poll(&mut cx) {
                Poll::Pending => *slot = Some(fut), // 放回槽位，等待下次 Waker 唤醒
                Poll::Ready(()) => {
                    println!("  [Executor] 任务完成，退出事件循环");
                    break;
                }
            }
        }
    }
}

fn main() {
    println!("=== Lab 1: 手写 TimerFuture + 极简 Executor ===");
    mini_block_on(async {
        println!("  [Async 业务] 准备 .await TimerFuture(80ms)...");
        let msg = TimerFuture::new(Duration::from_millis(80)).await;
        println!("  [Async 业务] 恢复执行，收到结果: {msg}");
    });
}
