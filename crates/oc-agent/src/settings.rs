//! Agent 运行设置、不可变运行配置与预算校验错误。

use serde::{Deserialize, Serialize};

/// 未显式配置时默认允许的最大模型调用次数。
pub const DEFAULT_MAX_MODEL_CALLS: u32 = 16;

/// 未来可由用户、项目或 Agent Profile 覆盖的 Agent 运行设置。
///
/// 当前先收敛模型步数预算；新增超时、重试或工具配额时应扩展本结构，
/// 而不是在状态机内部增加魔法数字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// 单次 AgentRun 允许的最大模型调用次数。
    pub max_model_calls: u32,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            max_model_calls: DEFAULT_MAX_MODEL_CALLS,
        }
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
        if settings.max_model_calls == 0 {
            return Err(AgentSettingsError::ZeroMaxModelCalls);
        }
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
}
