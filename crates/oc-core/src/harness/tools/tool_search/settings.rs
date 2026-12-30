//! 工具发现配置：开关、延迟 glob、强制加载白名单与默认返回数量。

use globset::Glob;
use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_DEFERRED_PATTERN, DEFAULT_LIMIT, MAX_DEFERRED_PATTERN_CHARS, MAX_DEFERRED_PATTERNS,
    MAX_LIMIT,
};

/// 工具发现运行设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolSearchSettings {
    /// 是否启用延迟工具与 `tool_search`。
    pub enabled: bool,
    /// 延迟工具名称 glob 模式。
    pub deferred_tools: Vec<String>,
    /// 强制立即加载的名称 glob 模式（优先级高于 `deferred_tools`）。
    pub always_load_tools: Vec<String>,
    /// `tool_search` 默认返回数量。
    pub default_limit: usize,
}

impl Default for ToolSearchSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            deferred_tools: vec![DEFAULT_DEFERRED_PATTERN.to_owned()],
            always_load_tools: Vec::new(),
            default_limit: DEFAULT_LIMIT,
        }
    }
}

impl ToolSearchSettings {
    /// 校验返回数量范围与 glob 模式合法性。
    pub fn validate(&self) -> Result<(), String> {
        if self.default_limit == 0 || self.default_limit > MAX_LIMIT {
            return Err(format!(
                "tools.tool_search_default_limit 必须在 1..={MAX_LIMIT} 之间"
            ));
        }
        validate_patterns("tools.deferred_tools", &self.deferred_tools)?;
        validate_patterns("tools.always_load_tools", &self.always_load_tools)?;
        Ok(())
    }
}

fn validate_patterns(key: &str, patterns: &[String]) -> Result<(), String> {
    if patterns.len() > MAX_DEFERRED_PATTERNS {
        return Err(format!("{key} 不能超过 {MAX_DEFERRED_PATTERNS} 项"));
    }
    for pattern in patterns {
        if pattern.trim().is_empty()
            || pattern.chars().count() > MAX_DEFERRED_PATTERN_CHARS
            || pattern.chars().any(char::is_control)
        {
            return Err(format!(
                "{key} 的模式必须非空、无控制字符且不超过 {MAX_DEFERRED_PATTERN_CHARS} 字符"
            ));
        }
        Glob::new(pattern).map_err(|error| format!("{key} 模式 {pattern:?} 无效：{error}"))?;
    }
    Ok(())
}
