//! 基线种子：项目/用户指令加载限制。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES, KEY_INSTRUCTIONS_MAX_DIRS,
    KEY_INSTRUCTIONS_MAX_FILE_BYTES, KEY_INSTRUCTIONS_MAX_TOTAL_BYTES,
    KEY_INSTRUCTIONS_MAX_TRACKED_DIRS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_INSTRUCTIONS_MAX_DIRS,
            category: "instructions",
            tags_json: r#"["instructions","context","limit"]"#,
            value_type: "integer",
            default_value_json: "8",
            description: "向上检索 AGENTS.override.md/AGENTS.md/CLAUDE.md 的最大目录层数（1..=64）",
            constraints_json: r#"{"min":1,"max":64}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_INSTRUCTIONS_MAX_FILE_BYTES,
            category: "instructions",
            tags_json: r#"["instructions","context","limit"]"#,
            value_type: "integer",
            default_value_json: "65536",
            description: "单个指令文件读取的最大字节数（1024..=1048576）",
            constraints_json: r#"{"min":1024,"max":1048576}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_INSTRUCTIONS_MAX_TOTAL_BYTES,
            category: "instructions",
            tags_json: r#"["instructions","context","limit"]"#,
            value_type: "integer",
            default_value_json: "131072",
            description: "一次指令加载的总字节预算（1024..=4194304）",
            constraints_json: r#"{"min":1024,"max":4194304}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_INSTRUCTIONS_MAX_CACHED_WORKSPACES,
            category: "instructions",
            tags_json: r#"["instructions","context","cache"]"#,
            value_type: "integer",
            default_value_json: "16",
            description: "指令加载器缓存的工作区数量上限（1..=256）",
            constraints_json: r#"{"min":1,"max":256}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_INSTRUCTIONS_MAX_TRACKED_DIRS,
            category: "instructions",
            tags_json: r#"["instructions","context","limit"]"#,
            value_type: "integer",
            default_value_json: "16",
            description: "单个 turn 按需追踪的子目录数量上限（1..=64）",
            constraints_json: r#"{"min":1,"max":64}"#,
            is_secret_ref: false,
        },
    ]
}
