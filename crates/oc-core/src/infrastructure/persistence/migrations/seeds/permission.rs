//! 基线种子：权限模式与声明式规则。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_PERMISSION_APPROVAL_TTL_MS, KEY_PERMISSION_MODE, KEY_PERMISSION_RULES,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_PERMISSION_MODE,
            category: "permission",
            tags_json: r#"["permission","policy"]"#,
            value_type: "enum",
            default_value_json: r#""default""#,
            description: "权限模式：default 默认评估，accept_edits 自动允许文件编辑，plan 只读计划，bypass 绕过审批（显式 deny 与安全护栏仍生效）",
            constraints_json: r#"{"allowed_values":["default","accept_edits","plan","bypass"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_PERMISSION_RULES,
            category: "permission",
            tags_json: r#"["permission","policy","rules"]"#,
            value_type: "json",
            default_value_json: "[]",
            description: "声明式权限规则数组：每条规则包含 id、subject、scope、effect（allow/ask/deny）、priority、reason 与可选 approval_ttl_ms",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_PERMISSION_APPROVAL_TTL_MS,
            category: "permission",
            tags_json: r#"["permission","approval","ttl"]"#,
            value_type: "duration_ms",
            default_value_json: "600000",
            description: "审批请求默认有效期（毫秒），规则 approval_ttl_ms 可覆盖",
            constraints_json: r#"{"min":1000,"max":86400000}"#,
            is_secret_ref: false,
        },
    ]
}
