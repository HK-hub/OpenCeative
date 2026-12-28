//! Agent Teams 配置：开关、成员上限、单轮模型调用预算与消息长度上限。

use serde::{Deserialize, Serialize};

/// 默认单个团队允许的队友数量上限（不含 lead）。
pub const DEFAULT_TEAM_MAX_MEMBERS: usize = 8;
/// 单个团队队友数量硬上限。
pub const MAX_TEAM_MAX_MEMBERS: usize = 16;
/// 默认单个队友每轮模型调用上限。
pub const DEFAULT_TEAM_MAX_MODEL_CALLS: u32 = 16;
/// 单个队友每轮模型调用硬上限。
pub const MAX_TEAM_MAX_MODEL_CALLS: u32 = 64;
/// 默认单条团队消息最大字符数。
pub const DEFAULT_TEAM_MAX_MESSAGE_CHARS: usize = 16_000;
/// 单条团队消息最小字符数。
pub const MIN_TEAM_MAX_MESSAGE_CHARS: usize = 256;
/// 单条团队消息硬上限。
pub const MAX_TEAM_MAX_MESSAGE_CHARS: usize = 65_536;

/// Agent Teams 运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamSettings {
    /// 是否启用团队工具与队友 worker。
    pub enabled: bool,
    /// 单个团队允许的队友数量上限（不含 lead）。
    pub max_members: usize,
    /// 单个队友每轮 turn 的模型调用上限。
    pub max_model_calls: u32,
    /// 团队邮箱单条消息最大字符数。
    pub max_message_chars: usize,
}

impl Default for TeamSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_members: DEFAULT_TEAM_MAX_MEMBERS,
            max_model_calls: DEFAULT_TEAM_MAX_MODEL_CALLS,
            max_message_chars: DEFAULT_TEAM_MAX_MESSAGE_CHARS,
        }
    }
}

impl TeamSettings {
    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_members == 0 || self.max_members > MAX_TEAM_MAX_MEMBERS {
            return Err(format!(
                "team.max_members 必须在 1..={MAX_TEAM_MAX_MEMBERS} 之间"
            ));
        }
        if self.max_model_calls == 0 || self.max_model_calls > MAX_TEAM_MAX_MODEL_CALLS {
            return Err(format!(
                "team.max_model_calls 必须在 1..={MAX_TEAM_MAX_MODEL_CALLS} 之间"
            ));
        }
        if self.max_message_chars < MIN_TEAM_MAX_MESSAGE_CHARS
            || self.max_message_chars > MAX_TEAM_MAX_MESSAGE_CHARS
        {
            return Err(format!(
                "team.max_message_chars 必须在 {MIN_TEAM_MAX_MESSAGE_CHARS}..={MAX_TEAM_MAX_MESSAGE_CHARS} 之间"
            ));
        }
        Ok(())
    }
}
