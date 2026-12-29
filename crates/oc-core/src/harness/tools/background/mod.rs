//! 后台任务工具类别：`background_start` / `background_list` / `background_output` / `background_kill`。
//!
//! 四个工具共享同一 [`BackgroundTaskManager`] 端口；启动经执行环境与统一工具管线
//! （Schema → 策略 → 审批 → 执行），输出按字节偏移增量读取并支持有界等待。

mod kill;
mod list;
mod output;
mod start;
mod wait;

pub use kill::BackgroundKillTool;
pub use list::BackgroundListTool;
pub use output::BackgroundOutputTool;
pub use start::BackgroundStartTool;
pub use wait::BackgroundWaitTool;
