//! `AgentRun` 状态迁移与 ticket 校验错误。

/// `AgentRun` 状态迁移与 ticket 校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentRunError {
    /// 当前阶段不允许该操作。
    #[error("当前阶段 {phase} 不允许该状态迁移")]
    InvalidTransition {
        /// 发生错误时的阶段名称。
        phase: &'static str,
    },
    /// ticket 属于另一个 run。
    #[error("ticket {ticket_id} 属于 run {actual}，期望 {expected}")]
    TicketRunMismatch {
        /// 出错的 ticket 标识。
        ticket_id: String,
        /// 状态机所属 run。
        expected: String,
        /// ticket 实际声明的 run。
        actual: String,
    },
    /// 同一批 ticket 中出现重复标识。
    #[error("重复的 ticket 标识：{0}")]
    DuplicateTicket(String),
    /// 工具结果引用了不在 pending 集合中的 ticket。
    #[error("未知的 ticket 标识：{0}")]
    UnknownTicket(String),
    /// 模型调用次数达到配置预算。
    #[error("模型调用预算已耗尽：{max_model_calls}")]
    StepBudgetExhausted {
        /// 配置的最大模型调用次数。
        max_model_calls: u32,
    },
    /// 模型响应缺少必要结果或同时携带互斥结果。
    #[error("模型响应无效：{0}")]
    InvalidModelResponse(&'static str),
    /// 运行已被取消。
    #[error("运行已取消")]
    Cancelled,
    /// 运行因内部策略失败终止。
    #[error("运行失败：{reason}")]
    Failed {
        /// 失败原因。
        reason: String,
    },
    /// 运行已完成，不能再次交付 `Done` 或取消。
    #[error("运行已完成")]
    AlreadyCompleted,
    /// 状态机内部不变量被破坏。
    #[error("内部不变量被破坏：{0}")]
    InternalInvariant(&'static str),
}
