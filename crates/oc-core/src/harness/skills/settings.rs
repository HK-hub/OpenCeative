//! 技能子系统配置。

use serde::{Deserialize, Serialize};

/// 技能索引注入的默认 token 预算。
pub const DEFAULT_SKILL_MAX_TOKENS: u64 = 1_200;

/// 技能运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSettings {
    /// 是否注入技能索引与启用 `load_skill` 工具。
    pub enabled: bool,
    /// 技能索引的 token 预算。
    pub max_tokens: u64,
}

impl Default for SkillSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tokens: DEFAULT_SKILL_MAX_TOKENS,
        }
    }
}

impl SkillSettings {
    /// 校验范围约束。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_tokens == 0 {
            return Err("skills.max_tokens 必须大于 0".to_owned());
        }
        Ok(())
    }
}
