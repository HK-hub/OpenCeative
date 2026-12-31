//! 基线种子：会话待办清单限制。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TODO_MAX_ACTIVE_FORM_CHARS, KEY_TODO_MAX_CONTENT_CHARS, KEY_TODO_MAX_ITEMS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_TODO_MAX_ITEMS,
            category: "todo",
            tags_json: r#"["todo","limit"]"#,
            value_type: "integer",
            default_value_json: "100",
            description: "单个会话最多保存的待办条数（1..=1000）",
            constraints_json: r#"{"min":1,"max":1000}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TODO_MAX_CONTENT_CHARS,
            category: "todo",
            tags_json: r#"["todo","limit"]"#,
            value_type: "integer",
            default_value_json: "500",
            description: "单条待办内容最大字符数（1..=10000）",
            constraints_json: r#"{"min":1,"max":10000}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TODO_MAX_ACTIVE_FORM_CHARS,
            category: "todo",
            tags_json: r#"["todo","limit"]"#,
            value_type: "integer",
            default_value_json: "200",
            description: "单条待办 active_form 最大字符数（1..=2000）",
            constraints_json: r#"{"min":1,"max":2000}"#,
            is_secret_ref: false,
        },
    ]
}
