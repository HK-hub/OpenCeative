//! 默认后台任务管理器实现：服务编排、进程监视与启动读流按职责拆分。
//!
//! - `service`：持有共享内存任务表与端口依赖，实现 [`DefaultBackgroundTaskManager`]；
//! - `entry`：内存任务条目与终态收敛；
//! - `monitor`：等待退出/终止、排空输出、持久化终态并触发完成回灌；
//! - `process`：经执行环境启动进程、流式读取与快照解码辅助。

mod entry;
mod monitor;
mod process;
mod service;

pub use service::DefaultBackgroundTaskManager;

use std::time::Duration;

/// 退出检测与终止信号共用的轮询窗口。
pub(super) const POLL_INTERVAL: Duration = Duration::from_millis(25);
/// 单次从子进程管道读取的块大小（字节）。
pub(super) const READ_CHUNK_BYTES: usize = 4 * 1024;
/// 进程退出后等待读取任务排空残余输出的上限；超时后中止读取，
/// 避免后代进程继承管道导致监视任务永久挂起（对齐 Codex 有界排空策略）。
pub(super) const OUTPUT_DRAIN_GRACE: Duration = Duration::from_millis(500);
/// 流式后台任务不捕获全量输出，pipe 模式忽略该字段。
pub(super) const STREAMING_CAPTURE_BYTES: usize = 0;
