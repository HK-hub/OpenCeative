//! 后台任务子系统：长耗时命令脱离 turn 同步等待，按会话管理、可按偏移增量读取输出。
//!
//! 与 `task_*` 的区别：任务板是**工作项**（人工/模型维护的计划），后台任务是
//! **运行中的进程**（有状态、输出、退出码与终止）。

pub(crate) mod buffer;
mod error;
mod manager;
mod notification;
mod ports;
mod settings;
mod types;

pub use error::BackgroundError;
pub use manager::DefaultBackgroundTaskManager;
#[cfg(test)]
pub(crate) use notification::format_notification;
pub use notification::{BackgroundRuntime, DefaultBackgroundCompletionSink};
pub use ports::{BackgroundCompletionSink, BackgroundFuture, BackgroundTaskManager};
pub use settings::{
    BackgroundSettings, DEFAULT_BACKGROUND_MAX_CONCURRENT, DEFAULT_BACKGROUND_MAX_OUTPUT_BYTES,
    DEFAULT_BACKGROUND_MAX_WAIT_MS, MAX_BACKGROUND_MAX_CONCURRENT, MAX_BACKGROUND_MAX_OUTPUT_BYTES,
    MAX_BACKGROUND_MAX_WAIT_MS, MIN_BACKGROUND_MAX_OUTPUT_BYTES, MIN_BACKGROUND_MAX_WAIT_MS,
};
pub use types::{
    BackgroundCompletion, BackgroundOutput, BackgroundStartRequest, BackgroundStatus,
    BackgroundTaskFinish, BackgroundTaskRecord, BackgroundTaskSnapshot,
};
