//! Harness 运行时统一错误类型。
//!
//! 错误码只包含稳定分类，不携带密钥、prompt 原文或完整工具参数。

use oc_agent::{AgentRunError, AgentSettingsError};

use crate::domain::error::StoreError;
use crate::harness::approval::ApprovalError;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::CompactionError;
use crate::harness::execution::ExecutionEnvironmentError;
use crate::harness::prompt_input::{PROMPT_INPUT_FAILURE_CODE, PromptInputError};
use crate::harness::provider::{CostError, ProviderError, ProviderErrorKind};
use crate::harness::settings::HarnessSettingsError;

/// Harness 执行错误。
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// 存储操作失败。
    #[error("存储错误：{0}")]
    Store(#[from] StoreError),
    /// Agent 状态机拒绝迁移或预算耗尽。
    #[error("Agent 状态机错误：{0}")]
    Agent(#[from] AgentRunError),
    /// AgentSettings 校验失败。
    #[error("Agent 设置错误：{0}")]
    AgentSettings(#[from] AgentSettingsError),
    /// HarnessSettings 校验失败。
    #[error("Harness 设置错误：{0}")]
    Settings(#[from] HarnessSettingsError),
    /// Provider 尚未配置。
    #[error("尚未配置可用的模型 Provider")]
    ProviderNotConfigured,
    /// Provider 调用或协议解析失败。
    #[error("Provider 错误：{0}")]
    Provider(#[from] ProviderError),
    /// 审批等待失败。
    #[error("审批错误：{0}")]
    Approval(#[from] ApprovalError),
    /// 上下文压缩失败。
    #[error("上下文压缩失败：{0}")]
    Compaction(#[from] CompactionError),
    /// 执行环境解析或能力检查失败。
    #[error("执行环境错误：{0}")]
    Execution(#[from] ExecutionEnvironmentError),
    /// 工具上下文初始化失败。
    #[error("工具上下文错误：{0}")]
    ToolSetup(String),
    /// 指定的工作目录不存在或不是目录。
    #[error("工作目录不可用：{0}")]
    InvalidWorkingDirectory(String),
    /// 成本账本写入或查询失败。
    #[error("成本账本错误：{0}")]
    Cost(#[from] CostError),
    /// run 预算耗尽。
    #[error("预算耗尽：{0}")]
    BudgetExceeded(#[from] BudgetExceeded),
    /// 模型返回了空文本且没有工具调用。
    #[error("模型返回空响应")]
    EmptyModelResponse,
    /// 同一工具参数在同一 turn 内重复失败，触发恢复环护栏。
    #[error("工具 {tool} 使用相同参数连续失败 {attempts} 次")]
    ToolFailureLoop {
        /// 工具名称。
        tool: String,
        /// 连续失败次数。
        attempts: u32,
    },
    /// 恢复策略无法继续，携带稳定失败分类。
    #[error("错误恢复失败：{reason}")]
    RecoveryExhausted {
        /// 稳定失败分类名。
        reason: &'static str,
    },
    /// 会话已有运行中的 turn。
    #[error("会话已有运行中的 turn")]
    ActiveTurnExists,
    /// 当前 turn 已收到取消信号。
    #[error("turn 已取消")]
    Cancelled,
    /// Hook 在 turn 开始前阻断了用户输入。
    #[error("Hook 阻断 {event}：{reason}")]
    HookBlocked {
        /// 触发阻断的 Hook 事件名。
        event: &'static str,
        /// 阻断原因（由 Hook 提供）。
        reason: String,
    },
    /// RequestFinish Hook 要求重试但达到配置上限。
    #[error("Hook 重试次数耗尽 {event}（{attempts} 次）：{reason}")]
    HookRetryExhausted {
        /// 触发事件名。
        event: &'static str,
        /// 已消耗的重试次数。
        attempts: u32,
        /// 最近一次重试原因。
        reason: String,
    },
    /// 会话引用了未注册的工作模式。
    #[error("不支持的工作模式：{0}")]
    InvalidMode(String),
    /// 会话引用了未注册的 Agent Profile。
    #[error("不支持的 Agent Profile：{0}")]
    InvalidAgentProfile(String),
    /// 消息附件无效（字段、来源或大小约束失败）。
    #[error("消息附件无效：{0}")]
    InvalidAttachment(String),
    /// 提示词输入解析或材料化失败（路径、命令、预算等）。
    #[error(transparent)]
    PromptInput(#[from] PromptInputError),
    /// 内部不变量或映射失败。
    #[error("内部错误：{0}")]
    Internal(String),
}

impl HarnessError {
    /// 返回写入事件与 RPC 的稳定失败码。
    pub fn failure_code(&self) -> &'static str {
        match self {
            Self::Store(_) => "store_error",
            Self::Agent(AgentRunError::StepBudgetExhausted { .. }) => "step_budget_exhausted",
            Self::Agent(_) => "agent_error",
            Self::AgentSettings(_) => "agent_settings_error",
            Self::Settings(_) => "harness_settings_error",
            Self::ProviderNotConfigured => "provider_not_configured",
            Self::Provider(error) => match error.kind() {
                ProviderErrorKind::NotConfigured => "provider_not_configured",
                ProviderErrorKind::Cancelled => "provider_cancelled",
                ProviderErrorKind::Auth => "provider_auth",
                ProviderErrorKind::InvalidRequest => "provider_invalid_request",
                ProviderErrorKind::RateLimited => "provider_rate_limited",
                ProviderErrorKind::UsageLimited => "provider_usage_limited",
                ProviderErrorKind::CircuitOpen => "provider_circuit_open",
                ProviderErrorKind::Overloaded => "provider_overloaded",
                ProviderErrorKind::Timeout => "provider_timeout",
                ProviderErrorKind::StreamAborted => "provider_stream_aborted",
                ProviderErrorKind::Transient => "provider_transient",
                ProviderErrorKind::ContextOverflow => "provider_context_overflow",
                ProviderErrorKind::Protocol => "provider_protocol_error",
                ProviderErrorKind::Cassette => "provider_cassette_error",
            },
            Self::Approval(ApprovalError::Cancelled) => "approval_cancelled",
            Self::Approval(ApprovalError::Expired) => "approval_expired",
            Self::Approval(_) => "approval_error",
            Self::Compaction(CompactionError::Cancelled) => "cancelled",
            Self::Compaction(_) => "compaction_error",
            Self::Execution(_) => "execution_environment_error",
            Self::ToolSetup(_) => "tool_setup_error",
            Self::InvalidWorkingDirectory(_) => "invalid_working_directory",
            Self::Cost(_) => "cost_ledger_error",
            Self::BudgetExceeded(error) => match error.kind {
                BudgetKind::ToolCalls => "tool_budget_exhausted",
                BudgetKind::TotalTokens => "token_budget_exhausted",
                BudgetKind::OutputTokens => "output_budget_exhausted",
                BudgetKind::CostMicros => "cost_budget_exhausted",
                BudgetKind::WallTimeMs => "wall_time_budget_exhausted",
            },
            Self::EmptyModelResponse => "empty_model_response",
            Self::ToolFailureLoop { .. } => "tool_failure_loop",
            Self::RecoveryExhausted { .. } => "recovery_exhausted",
            Self::ActiveTurnExists => "active_turn_exists",
            Self::Cancelled => "cancelled",
            Self::HookBlocked { .. } => "hook_blocked",
            Self::HookRetryExhausted { .. } => "hook_retry_exhausted",
            Self::InvalidMode(_) => "invalid_mode",
            Self::InvalidAgentProfile(_) => "invalid_agent_profile",
            Self::InvalidAttachment(_) => "invalid_attachment",
            Self::PromptInput(_) => PROMPT_INPUT_FAILURE_CODE,
            Self::Internal(_) => "internal_error",
        }
    }
}
