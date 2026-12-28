//! 基线种子：Skill 技能开关与注入预算。

use super::config::SeedConfig;
use crate::config_system::{KEY_SKILLS_ENABLED, KEY_SKILLS_MAX_TOKENS};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 2] = [
    SeedConfig {
        key: KEY_SKILLS_ENABLED,
        category: "skills",
        tags_json: r#"["skills","context"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否按激活规则把 Skill 指令注入模型上下文",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SKILLS_MAX_TOKENS,
        category: "skills",
        tags_json: r#"["skills","budget","token"]"#,
        value_type: "integer",
        default_value_json: "1200",
        description: "单次请求注入 Skill 指令的最大 token 预算",
        constraints_json: r#"{"min":1,"max":100000}"#,
        is_secret_ref: false,
    },
];
