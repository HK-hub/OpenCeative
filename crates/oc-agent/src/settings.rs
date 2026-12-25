//! Agent 运行设置、不可变运行配置与预算校验错误。

use serde::{Deserialize, Serialize};

/// 未显式配置时默认允许的最大模型调用次数。
pub const DEFAULT_MAX_MODEL_CALLS: u32 = 16;
/// 默认单 run 最大工具调用次数。
pub const DEFAULT_MAX_TOOL_CALLS: u32 = 64;
/// 默认单 run 输入+输出 token 上限。
pub const DEFAULT_MAX_TOTAL_TOKENS: u64 = 1_000_000;
/// 默认单 run 输出 token 上限。
pub const DEFAULT_MAX_OUTPUT_TOKENS: u64 = 200_000;
/// 默认单 run 估算成本上限（micro-USD，即 10 美元）。
pub const DEFAULT_MAX_COST_MICROS: u64 = 10_000_000;
/// 默认单 run 墙钟时间上限（毫秒）。
pub const DEFAULT_MAX_WALL_TIME_MS: u64 = 600_000;

/// 未来可由用户、项目或 Agent Profile 覆盖的 Agent 运行设置。
///
/// 当前先收敛模型步数预算；新增超时、重试或工具配额时应扩展本结构，
/// 而不是在状态机内部增加魔法数字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// 单次 AgentRun 允许的最大模型调用次数。
    pub max_model_calls: u32,
    /// 单次 AgentRun 允许的工具调用总次数。
    pub max_tool_calls: u32,
    /// 单次 AgentRun 累计输入+输出 token 上限。
    pub max_total_tokens: u64,
    /// 单次 AgentRun 累计输出 token 上限。
    pub max_output_tokens: u64,
    /// 单次 AgentRun 估算成本上限（micro-USD）。
    pub max_cost_micros: u64,
    /// 单次 AgentRun 墙钟时间上限（毫秒）。
    pub max_wall_time_ms: u64,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            max_model_calls: DEFAULT_MAX_MODEL_CALLS,
            max_tool_calls: DEFAULT_MAX_TOOL_CALLS,
            max_total_tokens: DEFAULT_MAX_TOTAL_TOKENS,
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
            max_cost_micros: DEFAULT_MAX_COST_MICROS,
            max_wall_time_ms: DEFAULT_MAX_WALL_TIME_MS,
        }
    }
}

impl AgentSettings {
    /// 校验全部预算字段范围与跨字段约束。
    pub fn validate(&self) -> Result<(), AgentSettingsError> {
        if self.max_model_calls == 0 {
            return Err(AgentSettingsError::ZeroMaxModelCalls);
        }
        if self.max_tool_calls == 0 {
            return Err(AgentSettingsError::ZeroMaxToolCalls);
        }
        if self.max_total_tokens == 0 {
            return Err(AgentSettingsError::ZeroMaxTotalTokens);
        }
        if self.max_output_tokens == 0 {
            return Err(AgentSettingsError::ZeroMaxOutputTokens);
        }
        if self.max_output_tokens > self.max_total_tokens {
            return Err(AgentSettingsError::OutputBudgetExceedsTotal);
        }
        if self.max_cost_micros == 0 {
            return Err(AgentSettingsError::ZeroMaxCostMicros);
        }
        if self.max_wall_time_ms == 0 {
            return Err(AgentSettingsError::ZeroMaxWallTimeMs);
        }
        Ok(())
    }
}

/// 单次 AgentRun 的不可变身份与预算配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRunConfig {
    /// 当前 run 的稳定标识。
    pub run_id: String,
    /// 所属会话标识。
    pub session_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
    /// 允许的最大模型调用次数。
    pub max_model_calls: u32,
}

impl AgentRunConfig {
    /// 使用显式预算创建运行配置。
    pub fn new(
        run_id: impl Into<String>,
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        max_model_calls: u32,
    ) -> Self {
        Self {
            run_id: run_id.into(),
            session_id: session_id.into(),
            turn_id: turn_id.into(),
            max_model_calls,
        }
    }

    /// 从 AgentSettings 解析预算并创建运行配置。
    ///
    /// 当 `max_model_calls` 为 0 时返回错误，避免创建一个必然失败的运行。
    pub fn from_settings(
        run_id: impl Into<String>,
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        settings: &AgentSettings,
    ) -> Result<Self, AgentSettingsError> {
        settings.validate()?;
        Ok(Self::new(
            run_id,
            session_id,
            turn_id,
            settings.max_model_calls,
        ))
    }
}

/// AgentSettings 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentSettingsError {
    /// 模型步数预算不能为 0。
    #[error("max_model_calls 必须大于 0")]
    ZeroMaxModelCalls,
    /// 工具调用预算不能为 0。
    #[error("max_tool_calls 必须大于 0")]
    ZeroMaxToolCalls,
    /// 总 token 预算不能为 0。
    #[error("max_total_tokens 必须大于 0")]
    ZeroMaxTotalTokens,
    /// 输出 token 预算不能为 0。
    #[error("max_output_tokens 必须大于 0")]
    ZeroMaxOutputTokens,
    /// 输出预算不能超过总 token 预算。
    #[error("max_output_tokens 不能大于 max_total_tokens")]
    OutputBudgetExceedsTotal,
    /// 成本预算不能为 0。
    #[error("max_cost_micros 必须大于 0")]
    ZeroMaxCostMicros,
    /// 墙钟预算不能为 0。
    #[error("max_wall_time_ms 必须大于 0")]
    ZeroMaxWallTimeMs,
}
