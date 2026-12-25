//! CLI/GUI 原始值解析与历史条数约束。

use serde_json::Value;

use super::constants::{DEFAULT_CONFIG_HISTORY_LIMIT, MAX_CONFIG_HISTORY_LIMIT};

/// 解析 CLI/GUI 传入的原始字符串：优先 JSON，失败则视为普通字符串。
pub fn parse_user_config_value(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

/// 将配置历史条数限制在有效范围内。
pub fn clamp_history_limit(limit: u32) -> u32 {
    if limit == 0 {
        DEFAULT_CONFIG_HISTORY_LIMIT
    } else {
        limit.min(MAX_CONFIG_HISTORY_LIMIT)
    }
}
