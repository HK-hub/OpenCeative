//! 基线种子：长期记忆开关、召回预算与写入约束。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_MEMORY_DECAY_HALF_LIFE_DAYS, KEY_MEMORY_ENABLED, KEY_MEMORY_MAX_CONTENT_CHARS,
    KEY_MEMORY_RECALL_MAX_TOKENS, KEY_MEMORY_RECALL_TOP_K, KEY_MEMORY_WRITE_ENABLED,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 6] = [
    SeedConfig {
        key: KEY_MEMORY_ENABLED,
        category: "memory",
        tags_json: r#"["memory","recall","context"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用长期记忆召回并注入模型上下文",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MEMORY_WRITE_ENABLED,
        category: "memory",
        tags_json: r#"["memory","write","tool"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否允许 remember/forget 工具写入与删除长期记忆",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MEMORY_RECALL_TOP_K,
        category: "memory",
        tags_json: r#"["memory","recall","budget"]"#,
        value_type: "integer",
        default_value_json: "5",
        description: "每次请求最多注入的记忆条数",
        constraints_json: r#"{"min":1,"max":50}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MEMORY_RECALL_MAX_TOKENS,
        category: "memory",
        tags_json: r#"["memory","recall","budget","token"]"#,
        value_type: "integer",
        default_value_json: "800",
        description: "每次请求注入记忆片段的最大 token 预算",
        constraints_json: r#"{"min":1,"max":100000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MEMORY_MAX_CONTENT_CHARS,
        category: "memory",
        tags_json: r#"["memory","write","limit"]"#,
        value_type: "integer",
        default_value_json: "2000",
        description: "单条记忆允许的最大字符数",
        constraints_json: r#"{"min":1,"max":20000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_MEMORY_DECAY_HALF_LIFE_DAYS,
        category: "memory",
        tags_json: r#"["memory","recall","ranking"]"#,
        value_type: "integer",
        default_value_json: "30",
        description: "记忆时间衰减半衰期（天），越小越偏向新记忆",
        constraints_json: r#"{"min":1,"max":3650}"#,
        is_secret_ref: false,
    },
];
