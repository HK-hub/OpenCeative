//! 基线种子：MCP 客户端目录刷新、分页与资源读取配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_MCP_AUTO_REFRESH, KEY_MCP_ELICITATION_TIMEOUT_MS, KEY_MCP_MAX_LIST_PAGES,
    KEY_MCP_RESOURCE_MAX_BYTES, KEY_MCP_RESTART_BASE_MS, KEY_MCP_RESTART_MAX_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 6] = [
    SeedConfig {
        key: KEY_MCP_AUTO_REFRESH,
        category: "mcp",
        tags_json: r#"["mcp","tools","refresh"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否订阅 MCP 目录变化通知（Legacy 回调 / 2026-07-28 subscriptions/listen）并自动刷新工具注册表",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MCP_MAX_LIST_PAGES,
        category: "mcp",
        tags_json: r#"["mcp","pagination","limit"]"#,
        value_type: "integer",
        default_value_json: "50",
        description: "MCP tools/resources/resource_templates/prompts 列表分页上限（1..=500）",
        constraints_json: r#"{"min":1,"max":500}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MCP_RESOURCE_MAX_BYTES,
        category: "mcp",
        tags_json: r#"["mcp","resources","limit"]"#,
        value_type: "integer",
        default_value_json: "1048576",
        description: "单个 MCP 文本资源读取上限（字节，1024..=16777216），超限时截断并标注",
        constraints_json: r#"{"min":1024,"max":16777216}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MCP_ELICITATION_TIMEOUT_MS,
        category: "mcp",
        tags_json: r#"["mcp","elicitation","timeout"]"#,
        value_type: "integer",
        default_value_json: "300000",
        description: "MCP Elicitation 等待用户响应超时（毫秒，1000..=3600000）",
        constraints_json: r#"{"min":1000,"max":3600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MCP_RESTART_BASE_MS,
        category: "mcp",
        tags_json: r#"["mcp","restart","backoff"]"#,
        value_type: "integer",
        default_value_json: "500",
        description: "MCP 会话失败后的重启退避基准（毫秒，50..=600000，且不超过 restart_max_ms）",
        constraints_json: r#"{"min":50,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MCP_RESTART_MAX_MS,
        category: "mcp",
        tags_json: r#"["mcp","restart","backoff"]"#,
        value_type: "integer",
        default_value_json: "30000",
        description: "MCP 会话重启退避上限（毫秒，50..=600000）",
        constraints_json: r#"{"min":50,"max":600000}"#,
        is_secret_ref: false,
    },
];
