//! 基线种子：Agent Teams 开关、成员上限、单轮模型预算与消息字符上限。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TEAM_ENABLED, KEY_TEAM_MAX_MEMBERS, KEY_TEAM_MAX_MESSAGE_CHARS, KEY_TEAM_MAX_MODEL_CALLS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 4] = [
    SeedConfig {
        key: KEY_TEAM_ENABLED,
        category: "team",
        tags_json: r#"["team","agents"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用 Agent Teams 工具（spawn_teammate/send_message/check_inbox/team_list）与队友 worker",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MEMBERS,
        category: "team",
        tags_json: r#"["team","limit"]"#,
        value_type: "integer",
        default_value_json: "8",
        description: "单个团队允许的队友数量上限（1..=16，不含 lead）",
        constraints_json: r#"{"min":1,"max":16}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MODEL_CALLS,
        category: "team",
        tags_json: r#"["team","budget","limit"]"#,
        value_type: "integer",
        default_value_json: "16",
        description: "单个队友每轮 turn 的模型调用次数上限（1..=64，与 agent.max_model_calls 取较小值）",
        constraints_json: r#"{"min":1,"max":64}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MESSAGE_CHARS,
        category: "team",
        tags_json: r#"["team","message","limit"]"#,
        value_type: "integer",
        default_value_json: "16000",
        description: "团队邮箱单条消息最大字符数（256..=65536）",
        constraints_json: r#"{"min":256,"max":65536}"#,
        is_secret_ref: false,
    },
];
