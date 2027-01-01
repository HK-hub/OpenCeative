//! 定时任务工具类别：`cron_create` / `cron_list` / `cron_delete` / `cron_pause` / `cron_resume`。
//!
//! 三个工具共享 `CronScheduler` 端口并仅操作当前会话的调度；工具以
//! `Weak` 持有调度器，避免与调度器持有的工具注册表形成引用环。

use std::sync::{Arc, Weak};

use crate::harness::cron::{CronError, CronScheduler};

use super::contract::{ToolContext, ToolError};

mod create;
mod delete;
mod format;
mod list;
mod pause;
mod resume;
mod update;

pub use create::CronCreateTool;
pub use delete::CronDeleteTool;
pub use list::CronListTool;
pub use pause::CronPauseTool;
pub use resume::CronResumeTool;
pub use update::CronUpdateTool;

const NO_SESSION: &str = "定时任务工具需要会话上下文";
const SCHEDULER_UNAVAILABLE: &str = "定时任务调度器不可用";

pub(super) fn require_session(context: &ToolContext) -> Result<String, ToolError> {
    context
        .session_id
        .clone()
        .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))
}

pub(super) fn upgrade_scheduler(
    scheduler: &Weak<dyn CronScheduler>,
) -> Result<Arc<dyn CronScheduler>, ToolError> {
    scheduler
        .upgrade()
        .ok_or_else(|| ToolError::Cron(SCHEDULER_UNAVAILABLE.to_owned()))
}

pub(super) fn map_cron_error(error: CronError) -> ToolError {
    match error {
        CronError::InvalidCron(_)
        | CronError::InvalidTimezone(_)
        | CronError::InvalidPrompt(_)
        | CronError::InvalidName(_) => ToolError::InvalidArguments(error.to_string()),
        other => ToolError::Cron(other.to_string()),
    }
}
