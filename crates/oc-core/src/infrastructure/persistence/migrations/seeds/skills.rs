//! 基线种子：Skill 技能开关与注入预算。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_SKILLS_ENABLED, KEY_SKILLS_MAX_TOKENS, KEY_SKILLS_SEARCH_DEFAULT_LIMIT,
    KEY_SKILLS_SEARCH_ENABLED,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 4] = [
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
    SeedConfig {
        key: KEY_SKILLS_SEARCH_ENABLED,
        category: "skills",
        tags_json: r#"["skills","search"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用 skill_search 工具与技能索引省略提示",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SKILLS_SEARCH_DEFAULT_LIMIT,
        category: "skills",
        tags_json: r#"["skills","search","limit"]"#,
        value_type: "integer",
        default_value_json: "20",
        description: "skill_search 默认返回的最大技能数量（1..=50）",
        constraints_json: r#"{"min":1,"max":50}"#,
        is_secret_ref: false,
    },
];
