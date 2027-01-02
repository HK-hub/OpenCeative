//! 基线种子：`/btw` 一次性侧问配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_SIDE_QUESTION_ENABLED, KEY_SIDE_QUESTION_MAX_OUTPUT_TOKENS,
    KEY_SIDE_QUESTION_MAX_QUESTION_CHARS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 3] = [
    SeedConfig {
        key: KEY_SIDE_QUESTION_ENABLED,
        category: "side_question",
        tags_json: r#"["side_question","tui","model"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否允许 `/btw` 一次性侧问（不写入会话消息与事件，但记录模型账单）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SIDE_QUESTION_MAX_QUESTION_CHARS,
        category: "side_question",
        tags_json: r#"["side_question","validation"]"#,
        value_type: "integer",
        default_value_json: "8000",
        description: "侧问问题允许的最大字符数（1..=32000）",
        constraints_json: r#"{"min":1,"max":32000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SIDE_QUESTION_MAX_OUTPUT_TOKENS,
        category: "side_question",
        tags_json: r#"["side_question","budget","model"]"#,
        value_type: "integer",
        default_value_json: "2048",
        description: "单次侧问模型输出 token 上限（1..=32768）",
        constraints_json: r#"{"min":1,"max":32768}"#,
        is_secret_ref: false,
    },
];
