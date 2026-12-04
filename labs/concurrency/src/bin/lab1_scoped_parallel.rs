use std::thread;

// ============================================================
// 反例：普通 thread::spawn 要求 F: 'static，无法直接借用当前栈帧切片
// 取消注释会触发 E0597: `data` does not live long enough
// ============================================================
// fn bad_spawn_borrow(data: &[u64]) {
//     thread::spawn(|| {
//         println!("len = {}", data.len());
//     });
// }

// ============================================================
// 正解：std::thread::scope 保证所有子线程在 scope 结束前自动 join，
// 因此允许子线程零拷贝借用外层栈帧数据（无需 Arc，无需 clone）
// ============================================================
fn parallel_sum(data: &[u64], workers: usize) -> u64 {
    let chunk_size = data.len().div_ceil(workers.max(1));

    thread::scope(|s| {
        let mut handles = Vec::new();

        for (idx, chunk) in data.chunks(chunk_size).enumerate() {
            // chunk 是 &[u64] 普通借用，直接跨线程读取，零堆分配
            let h = s.spawn(move || {
                let part: u64 = chunk.iter().sum();
                println!("  [worker {idx}] 处理 {} 个元素，局部和 = {part}", chunk.len());
                part
            });
            handles.push(h);
        }

        handles
            .into_iter()
            .map(|h| h.join().expect("worker panicked"))
            .sum()
    })
    // 离开 scope 时，编译器与运行时保证所有子线程已退出，data 借用安全结束
}

fn main() {
    println!("=== Lab 1: thread::scope 零拷贝分片并行聚合 ===");
    let data: Vec<u64> = (1..=100_000).collect();
    let expected: u64 = data.iter().sum();

    let actual = parallel_sum(&data, 4);
    println!("  并行聚合结果 = {actual}，串行校验 = {expected}");
    assert_eq!(actual, expected);
}
