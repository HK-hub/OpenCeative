//! 预算限制、用量与违例类型。

use oc_agent::AgentSettings;
use serde::{Deserialize, Serialize};

/// 预算维度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetKind {
    /// 工具调用次数。
    ToolCalls,
    /// 输入+输出 token 总量。
    TotalTokens,
    /// 输出 token 总量。
    OutputTokens,
    /// 估算成本（micro-USD）。
    CostMicros,
    /// 墙钟耗时（毫秒）。
    WallTimeMs,
}

impl BudgetKind {
    /// 返回稳定名称，用于指标与错误码。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ToolCalls => "tool_calls",
            Self::TotalTokens => "total_tokens",
            Self::OutputTokens => "output_tokens",
            Self::CostMicros => "cost_micros",
            Self::WallTimeMs => "wall_time_ms",
        }
    }
}

impl std::fmt::Display for BudgetKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

/// 单次 run 的预算上限。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BudgetLimits {
    /// 工具调用次数上限。
    pub max_tool_calls: u32,
    /// 输入+输出 token 上限。
    pub max_total_tokens: u64,
    /// 输出 token 上限。
    pub max_output_tokens: u64,
    /// 估算成本上限（micro-USD）。
    pub max_cost_micros: u64,
    /// 墙钟耗时上限（毫秒）。
    pub max_wall_time_ms: u64,
}

impl BudgetLimits {
    /// 从 AgentSettings 派生预算上限。
    pub fn from_agent_settings(settings: &AgentSettings) -> Self {
        Self {
            max_tool_calls: settings.max_tool_calls,
            max_total_tokens: settings.max_total_tokens,
            max_output_tokens: settings.max_output_tokens,
            max_cost_micros: settings.max_cost_micros,
            max_wall_time_ms: settings.max_wall_time_ms,
        }
    }

    /// 返回指定维度的上限。
    pub fn limit(&self, kind: BudgetKind) -> u64 {
        match kind {
            BudgetKind::ToolCalls => u64::from(self.max_tool_calls),
            BudgetKind::TotalTokens => self.max_total_tokens,
            BudgetKind::OutputTokens => self.max_output_tokens,
            BudgetKind::CostMicros => self.max_cost_micros,
            BudgetKind::WallTimeMs => self.max_wall_time_ms,
        }
    }
}

/// 单次 run 已消耗预算快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BudgetUsage {
    /// 已执行或已预留的工具调用数。
    pub tool_calls: u32,
    /// 累计输入+输出 token。
    pub total_tokens: u64,
    /// 累计输出 token。
    pub output_tokens: u64,
    /// 累计估算成本（micro-USD）。
    pub cost_micros: u64,
    /// 自 run 开始以来的墙钟耗时（毫秒）。
    pub elapsed_ms: u64,
}

/// 一次模型响应带来的增量用量。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BudgetUsageUpdate {
    /// 本次输入+输出 token。
    pub total_tokens: u64,
    /// 本次输出 token。
    pub output_tokens: u64,
    /// 本次估算成本（micro-USD）。
    pub cost_micros: u64,
}

/// 预算快照。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BudgetSnapshot {
    /// 上限。
    pub limits: BudgetLimits,
    /// 用量。
    pub usage: BudgetUsage,
}

/// 预算耗尽错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("预算耗尽：{kind} 已使用 {used}，上限 {limit}")]
pub struct BudgetExceeded {
    /// 超限维度。
    pub kind: BudgetKind,
    /// 已使用量；成功预留前失败时为当前已用量。
    pub used: u64,
    /// 配置上限。
    pub limit: u64,
}

impl BudgetExceeded {
    /// 构造预算耗尽错误。
    pub fn new(kind: BudgetKind, used: u64, limit: u64) -> Self {
        Self { kind, used, limit }
    }
}
