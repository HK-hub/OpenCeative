//! 进程内存峰值基准：以 `sysinfo` 安全 API 采样当前进程 RSS，记录关键工作负载的峰值增量。
//!
//! 运行：`cargo bench -p oc-core --bench memory_peak`
//! 输出每行 `workload=<name> baseline_bytes=<n> peak_bytes=<n> delta_bytes=<n>`，
//! 夜间作业据此做趋势对比；不依赖任何 unsafe 代码或平台专用 FFI。

use std::hint::black_box;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use oc_core::harness::terminal_session::OutputRing;
use oc_core::harness::{
    ContextBudgetInput, ContextBudgetPlanner, DefaultContextBudgetPlanner, TiktokenTokenEstimator,
    TokenEstimator, default_capabilities,
};
use sysinfo::{Pid, ProcessesToUpdate, System};

const SAMPLE_INTERVAL: Duration = Duration::from_millis(5);
const RING_BYTES: usize = 8 * 1024 * 1024;
const CHUNK_BYTES: usize = 4 * 1024;
const TOKEN_TEXT_REPEAT: usize = 2_048;

fn current_pid() -> Pid {
    sysinfo::get_current_pid().expect("读取当前进程 PID")
}

fn read_rss_bytes(system: &mut System, pid: Pid) -> u64 {
    system.refresh_processes(ProcessesToUpdate::Some(&[pid]), true);
    system
        .process(pid)
        .map(|process| process.memory())
        .unwrap_or(0)
}

fn measure<F: FnOnce()>(name: &str, workload: F) {
    let pid = current_pid();
    let mut system = System::new();
    let baseline = read_rss_bytes(&mut system, pid);
    let stop = Arc::new(AtomicBool::new(false));
    let peak = Arc::new(AtomicU64::new(baseline));
    let sampler = {
        let stop = Arc::clone(&stop);
        let peak = Arc::clone(&peak);
        std::thread::spawn(move || {
            let mut system = System::new();
            while !stop.load(Ordering::Relaxed) {
                let rss = read_rss_bytes(&mut system, pid);
                peak.fetch_max(rss, Ordering::Relaxed);
                std::thread::sleep(SAMPLE_INTERVAL);
            }
            let rss = read_rss_bytes(&mut system, pid);
            peak.fetch_max(rss, Ordering::Relaxed);
        })
    };
    workload();
    let after = read_rss_bytes(&mut system, pid);
    peak.fetch_max(after, Ordering::Relaxed);
    stop.store(true, Ordering::Relaxed);
    let _ = sampler.join();
    let peak_bytes = peak.load(Ordering::Relaxed);
    println!(
        "workload={name} baseline_bytes={baseline} peak_bytes={peak_bytes} delta_bytes={}",
        peak_bytes.saturating_sub(baseline)
    );
}

fn workload_terminal_ring() {
    let mut ring = OutputRing::new(RING_BYTES);
    let chunk = vec![b'x'; CHUNK_BYTES];
    for _ in 0..(RING_BYTES / CHUNK_BYTES + 128) {
        ring.push(black_box(&chunk));
    }
    let total = ring.total_written();
    let _ = black_box(ring.read_after(total.saturating_sub(64 * 1024), 64 * 1024));
}

fn workload_tokenizer() {
    let estimator = TiktokenTokenEstimator::new();
    let text = "OpenCreative memory benchmark text ".repeat(TOKEN_TEXT_REPEAT);
    for _ in 0..4 {
        black_box(estimator.estimate_text(black_box(&text)));
    }
}

fn workload_context_budget() {
    let capabilities = default_capabilities("gpt-5");
    let planner = DefaultContextBudgetPlanner;
    for _ in 0..100_000 {
        let plan = planner.plan(ContextBudgetInput {
            capabilities: &capabilities,
            configured_context_window_tokens: 128_000,
            configured_reserve_tokens: 16_000,
            estimated_tokens: 32_000,
        });
        black_box(plan);
    }
}

fn main() {
    measure("terminal_output_ring_8mib", workload_terminal_ring);
    measure("tokenizer_large_text", workload_tokenizer);
    measure("context_budget_planning", workload_context_budget);
}
