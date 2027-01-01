//! Cron 定时任务调度：持久化定义、croner/jiff 时间计算、CAS 认领与 turn 注入。
//!
//! 调度定义与运行历史保存在 SQLite；到期时向绑定会话注入
//! `<scheduled-task>` harness 消息，并复用 `TurnRegistry` 与
//! `StateMachineAgentLoop::run_injected_turn` 执行，不新增第二套 Agent 循环。

pub(crate) mod calculator;
mod error;
mod message;
mod ports;
mod runtime;
mod scheduler;
mod settings;
mod types;
mod worker;

#[cfg(test)]
pub(crate) use calculator::{
    describe_expression, format_local_ms, next_occurrence_ms, parse_expression, resolve_timezone,
};
pub use error::CronError;
#[cfg(test)]
pub(crate) use message::format_scheduled_task_message;
pub use ports::{CronFuture, CronScheduler};
pub use runtime::CronRuntime;
pub use scheduler::DefaultCronScheduler;
pub use settings::{
    CronSettings, DEFAULT_CRON_MAX_AGE_DAYS, DEFAULT_CRON_MAX_CONCURRENT,
    DEFAULT_CRON_MAX_SCHEDULES, DEFAULT_CRON_POLL_INTERVAL_MS, MAX_CRON_MAX_AGE_DAYS,
    MAX_CRON_MAX_CONCURRENT, MAX_CRON_MAX_SCHEDULES, MAX_CRON_POLL_INTERVAL_MS,
    MIN_CRON_POLL_INTERVAL_MS, UnattendedApproval,
};
pub use types::{
    CronCreateRequest, CronDraft, CronOutcome, CronRun, CronRunFinish, CronRunNowOutcome,
    CronRunStart, CronRunStatus, CronSchedule, CronScheduleTransition, CronStatus, CronTickReport,
    CronUpdateRequest, DEFAULT_CRON_NAME, DEFAULT_CRON_NAME_CHARS, DEFAULT_CRON_TIMEZONE,
    LATE_AFTER_MS, MAX_CRON_ERROR_CHARS, MAX_CRON_EXPRESSION_CHARS, MAX_CRON_NAME_CHARS,
    MAX_CRON_PROMPT_CHARS, MAX_CRON_PROMPT_PREVIEW_CHARS,
};
pub use worker::run_cron_worker;
