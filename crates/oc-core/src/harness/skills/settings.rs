//! 技能子系统配置。

use serde::{Deserialize, Serialize};

/// 技能索引注入的默认 token 预算。
pub const DEFAULT_SKILL_MAX_TOKENS: u64 = 1_200;
/// 技能搜索默认开启。
pub const DEFAULT_SKILL_SEARCH_ENABLED: bool = true;
/// 技能搜索默认返回数量。
pub const DEFAULT_SKILL_SEARCH_LIMIT: usize = 20;
/// 技能搜索返回数量上限。
pub const MAX_SKILL_SEARCH_LIMIT: usize = 50;

/// 技能运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSettings {
    /// 是否注入技能索引与启用 `load_skill` 工具。
    pub enabled: bool,
    /// 技能索引的 token 预算。
    pub max_tokens: u64,
    /// 是否注册 `skill_search` 并输出索引省略提示。
    pub search_enabled: bool,
    /// `skill_search` 默认返回数量。
    pub search_default_limit: usize,
}

impl Default for SkillSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_tokens: DEFAULT_SKILL_MAX_TOKENS,
            search_enabled: DEFAULT_SKILL_SEARCH_ENABLED,
            search_default_limit: DEFAULT_SKILL_SEARCH_LIMIT,
        }
    }
}

impl SkillSettings {
    /// 校验范围约束。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_tokens == 0 {
            return Err("skills.max_tokens 必须大于 0".to_owned());
        }
        if self.search_default_limit == 0 || self.search_default_limit > MAX_SKILL_SEARCH_LIMIT {
            return Err(format!(
                "skills.search_default_limit 必须在 1..={MAX_SKILL_SEARCH_LIMIT} 之间"
            ));
        }
        Ok(())
    }
}
