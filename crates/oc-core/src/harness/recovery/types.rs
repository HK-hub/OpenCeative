//! 恢复分类、动作、决策与单 turn 状态。

use std::collections::BTreeMap;

/// 输出截断后注入的续写提示。
pub const CONTINUATION_PROMPT: &str = "Output token limit hit. Resume directly — no apology, no recap of what you were doing. Pick up mid-thought if that is where the cut happened. Break remaining work into smaller pieces.";
/// 空响应后注入的纠正提示。
pub const EMPTY_RESPONSE_PROMPT: &str = "Your previous response was empty. Continue by providing a substantive answer or calling an appropriate tool.";

/// 稳定失败分类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailureKind {
    /// 输出被 max output tokens 截断。
    MaxOutputTokens,
    /// 上下文超限。
    ContextOverflow,
    /// 限流（429）。
    RateLimited,
    /// 上游账户用量/配额耗尽。
    UsageLimited,
    /// 过载（529）。
    Overloaded,
    /// 瞬态网络/5xx。
    Transient,
    /// 超时。
    Timeout,
    /// 流在完成前中断。
    StreamAborted,
    /// 熔断器打开。
    CircuitOpen,
    /// 认证失败。
    Auth,
    /// 请求/参数非法。
    InvalidRequest,
    /// 协议解析失败。
    Protocol,
    /// 内容被 Provider 阻断。
    ContentBlocked,
    /// 模型返回空响应。
    EmptyResponse,
    /// 同工具参数重复失败。
    ToolFailureLoop,
    /// 用户或调度器取消。
    Cancelled,
    /// 预算耗尽。
    BudgetExhausted,
    /// 存储失败。
    Storage,
    /// 配置错误。
    Configuration,
    /// Hook 阻断。
    HookBlocked,
    /// 未分类错误。
    Unknown,
}

impl FailureKind {
    /// 稳定字符串，用于事件 payload 与指标属性。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaxOutputTokens => "max_output_tokens",
            Self::ContextOverflow => "context_overflow",
            Self::RateLimited => "rate_limited",
            Self::UsageLimited => "usage_limited",
            Self::Overloaded => "overloaded",
            Self::Transient => "transient",
            Self::Timeout => "timeout",
            Self::StreamAborted => "stream_aborted",
            Self::CircuitOpen => "circuit_open",
            Self::Auth => "auth",
            Self::InvalidRequest => "invalid_request",
            Self::Protocol => "protocol",
            Self::ContentBlocked => "content_blocked",
            Self::EmptyResponse => "empty_response",
            Self::ToolFailureLoop => "tool_failure_loop",
            Self::Cancelled => "cancelled",
            Self::BudgetExhausted => "budget_exhausted",
            Self::Storage => "storage",
            Self::Configuration => "configuration",
            Self::HookBlocked => "hook_blocked",
            Self::Unknown => "unknown",
        }
    }
}

/// 恢复动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// 升级本次请求的输出 token 上限并重试同一请求。
    EscalateMaxOutputTokens {
        /// 新的输出 token 上限。
        max_output_tokens: u64,
    },
    /// 保留已生成的部分输出并注入续写提示。
    ContinueOutput {
        /// 第几次续写（从 1 开始）。
        attempt: u32,
        /// 注入的提示。
        prompt: &'static str,
    },
    /// 执行一次 reactive compact 后重试。
    ReactiveCompact,
    /// 切换到 fallback 模型后重试。
    SwitchModel {
        /// fallback 模型标识。
        model: String,
    },
    /// 重试一次中断的流。
    RetryStream {
        /// 第几次重试（从 1 开始）。
        attempt: u32,
        /// 等待毫秒数。
        delay_ms: u64,
    },
    /// 安全失败。
    Fail,
    /// 传播取消。
    Cancel,
}

impl RecoveryAction {
    /// 稳定字符串，用于事件 payload 与指标属性。
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EscalateMaxOutputTokens { .. } => "escalate_max_output_tokens",
            Self::ContinueOutput { .. } => "continue_output",
            Self::ReactiveCompact => "reactive_compact",
            Self::SwitchModel { .. } => "switch_model",
            Self::RetryStream { .. } => "retry_stream",
            Self::Fail => "fail",
            Self::Cancel => "cancel",
        }
    }

    /// 事件中可选的尝试序号。
    pub fn attempt(&self) -> Option<u32> {
        match self {
            Self::ContinueOutput { attempt, .. } | Self::RetryStream { attempt, .. } => {
                Some(*attempt)
            }
            _ => None,
        }
    }
}

/// 稳定恢复原因（事件/指标使用）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryReason {
    /// 输出 token 升级。
    MaxOutputTokensEscalate,
    /// 输出续写。
    MaxOutputTokensContinue,
    /// 上下文压缩重试。
    ContextOverflowCompact,
    /// 过载切换模型。
    OverloadFallback,
    /// 流中断重试。
    StreamRetry,
    /// 空响应纠正。
    EmptyResponseRetry,
    /// 工具失败环。
    ToolFailureLoop,
    /// 不可恢复。
    NotRecoverable,
    /// 取消。
    Cancelled,
}

impl RecoveryReason {
    /// 稳定字符串，用于事件 payload 与指标属性。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::MaxOutputTokensEscalate => "max_output_tokens_escalate",
            Self::MaxOutputTokensContinue => "max_output_tokens_continue",
            Self::ContextOverflowCompact => "context_overflow_compact",
            Self::OverloadFallback => "overload_fallback",
            Self::StreamRetry => "stream_retry",
            Self::EmptyResponseRetry => "empty_response_retry",
            Self::ToolFailureLoop => "tool_failure_loop",
            Self::NotRecoverable => "not_recoverable",
            Self::Cancelled => "cancelled",
        }
    }
}

/// 一次恢复决策。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryDecision {
    /// 失败分类。
    pub failure: FailureKind,
    /// 恢复原因。
    pub reason: RecoveryReason,
    /// 要执行的动作。
    pub action: RecoveryAction,
}

/// 单个 turn 的恢复状态；由 AgentLoop 独占持有，不跨 turn 复用。
#[derive(Debug, Clone)]
pub struct RecoveryState {
    model: String,
    model_switched: bool,
    max_output_tokens_override: Option<u64>,
    output_escalated: bool,
    continuations: u32,
    reactive_compactions: u32,
    stream_retries: u32,
    empty_retries: u32,
    tried_models: Vec<String>,
    tool_failures: BTreeMap<String, u32>,
}

impl RecoveryState {
    /// 以当前生效模型创建状态。
    pub fn new(model: impl Into<String>) -> Self {
        let model = model.into();
        Self {
            tried_models: vec![model.clone()],
            model,
            model_switched: false,
            max_output_tokens_override: None,
            output_escalated: false,
            continuations: 0,
            reactive_compactions: 0,
            stream_retries: 0,
            empty_retries: 0,
            tool_failures: BTreeMap::new(),
        }
    }

    /// 当前生效模型（可能因 fallback 切换）。
    pub fn model(&self) -> &str {
        &self.model
    }

    /// 当前请求的输出 token 上限覆盖。
    pub fn max_output_tokens_override(&self) -> Option<u64> {
        self.max_output_tokens_override
    }

    /// 是否已执行输出 token 升级。
    pub fn output_escalated(&self) -> bool {
        self.output_escalated
    }

    /// 已执行续写次数。
    pub fn continuations(&self) -> u32 {
        self.continuations
    }

    /// 已执行 reactive compact 次数。
    pub fn reactive_compactions(&self) -> u32 {
        self.reactive_compactions
    }

    /// 已执行流重试次数。
    pub fn stream_retries(&self) -> u32 {
        self.stream_retries
    }

    /// 已执行空响应重试次数。
    pub fn empty_retries(&self) -> u32 {
        self.empty_retries
    }

    /// 是否已切换过 fallback 模型。
    pub fn switched_model(&self) -> bool {
        self.model_switched
    }

    /// 返回模型是否已在本 turn 尝试过（含初始模型）。
    pub fn has_tried(&self, model: &str) -> bool {
        self.tried_models.iter().any(|tried| tried == model)
    }

    /// 记录本 turn 实际尝试过的模型，防止 fallback 重复选中已失败模型。
    ///
    /// 与 [`Self::switch_model`] 不同：仅加入已尝试集合，不改变当前生效模型，
    /// 也不改变 [`Self::switched_model`] 语义（技能模型覆盖仍可继续生效）。
    pub fn record_attempted_model(&mut self, model: &str) {
        if !self.tried_models.iter().any(|tried| tried == model) {
            self.tried_models.push(model.to_owned());
        }
    }

    /// 记录输出 token 升级。
    pub fn record_escalation(&mut self, max_output_tokens: u64) {
        self.max_output_tokens_override = Some(max_output_tokens);
        self.output_escalated = true;
    }

    /// 记录一次输出续写。
    pub fn record_continuation(&mut self) {
        self.continuations = self.continuations.saturating_add(1);
    }

    /// 记录一次 reactive compact。
    pub fn record_reactive_compaction(&mut self) {
        self.reactive_compactions = self.reactive_compactions.saturating_add(1);
    }

    /// 记录一次流重试。
    pub fn record_stream_retry(&mut self) {
        self.stream_retries = self.stream_retries.saturating_add(1);
    }

    /// 记录一次空响应重试。
    pub fn record_empty_retry(&mut self) {
        self.empty_retries = self.empty_retries.saturating_add(1);
    }

    /// 切换到 fallback 模型。
    pub fn switch_model(&mut self, model: impl Into<String>) {
        let model = model.into();
        if !self.tried_models.contains(&model) {
            self.tried_models.push(model.clone());
        }
        self.model = model;
        self.model_switched = true;
    }

    /// 记录一次工具失败并返回连续失败次数。
    pub fn record_tool_failure(&mut self, fingerprint: impl Into<String>) -> u32 {
        let count = self.tool_failures.entry(fingerprint.into()).or_insert(0);
        *count = count.saturating_add(1);
        *count
    }

    /// 工具成功后清除该指纹的失败计数。
    pub fn clear_tool_failure(&mut self, fingerprint: &str) {
        self.tool_failures.remove(fingerprint);
    }
}
