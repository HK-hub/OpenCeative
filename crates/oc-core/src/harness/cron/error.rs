//! Cron 调度领域错误。

use crate::domain::error::StoreError;

/// Cron 调度、校验与持久化错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    /// 配置禁用定时任务时拒绝创建。
    #[error("定时任务功能未启用")]
    Disabled,
    /// Cron 表达式无效或无法计算未来触发时间。
    #[error("Cron 表达式无效：{0}")]
    InvalidCron(String),
    /// 时区名称无效或无法解析。
    #[error("时区无效：{0}")]
    InvalidTimezone(String),
    /// 提示词为空、含非法字符或超长。
    #[error("定时任务提示词无效：{0}")]
    InvalidPrompt(String),
    /// 任务名称为空或超长。
    #[error("定时任务名称无效：{0}")]
    InvalidName(String),
    /// 活跃任务数量达到全局上限。
    #[error("活跃定时任务数量已达上限（{0}）")]
    TooManySchedules(usize),
    /// 绑定会话不存在。
    #[error("会话不存在：{0}")]
    SessionNotFound(String),
    /// 定时任务不存在或不属于该会话。
    #[error("定时任务不存在：{0}")]
    NotFound(String),
    /// 任务当前状态不允许该操作（例如暂停已完成任务或恢复已过期任务）。
    #[error("定时任务状态不允许该操作：{0}")]
    InvalidState(String),
    /// 存储层错误。
    #[error("存储错误：{0}")]
    Store(String),
    /// 内部不变量或时间换算失败。
    #[error("内部错误：{0}")]
    Internal(String),
}

impl From<StoreError> for CronError {
    fn from(error: StoreError) -> Self {
        Self::Store(error.to_string())
    }
}
