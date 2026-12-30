//! 基线种子：会话目标（Goal）子系统开关、预算与阈值。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_GOAL_AUTO_CONTINUE, KEY_GOAL_BLOCKED_AFTER_TURNS, KEY_GOAL_ENABLED,
    KEY_GOAL_MAX_ACTIVE_TIME_MS, KEY_GOAL_MAX_OBJECTIVE_CHARS, KEY_GOAL_MAX_REQUESTS,
    KEY_GOAL_MAX_TURNS, KEY_GOAL_NO_PROGRESS_TURNS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 8] = [
    SeedConfig {
        key: KEY_GOAL_ENABLED,
        category: "goal",
        tags_json: r#"["goal","agent"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用会话目标（Goal）工具、上下文注入与自动续跑",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_AUTO_CONTINUE,
        category: "goal",
        tags_json: r#"["goal","agent","loop"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "active 目标在 turn 结束后是否自动继续下一轮目标 turn",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_MAX_TURNS,
        category: "goal",
        tags_json: r#"["goal","budget","turn"]"#,
        value_type: "integer",
        default_value_json: "50",
        description: "新建目标的默认轮次上限（1..=200）",
        constraints_json: r#"{"min":1,"max":200}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_MAX_OBJECTIVE_CHARS,
        category: "goal",
        tags_json: r#"["goal","validation"]"#,
        value_type: "integer",
        default_value_json: "4000",
        description: "目标描述允许的最大字符数（100..=8000，对标 Claude Code/Codex/OpenCode 的 4000 上限）",
        constraints_json: r#"{"min":100,"max":8000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_BLOCKED_AFTER_TURNS,
        category: "goal",
        tags_json: r#"["goal","validation","safety"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "模型报告 blocked 所需的最少目标轮数（1..=20，对齐 Codex/OpenCode 3 轮规则）",
        constraints_json: r#"{"min":1,"max":20}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_NO_PROGRESS_TURNS,
        category: "goal",
        tags_json: r#"["goal","budget","safety"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "连续无进展轮数达到该值后自动暂停目标（1..=20）",
        constraints_json: r#"{"min":1,"max":20}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_MAX_REQUESTS,
        category: "goal",
        tags_json: r#"["goal","budget","request"]"#,
        value_type: "integer",
        default_value_json: "0",
        description: "新目标默认模型请求预算；0 表示不限制（上限 1000000）",
        constraints_json: r#"{"min":0,"max":1000000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_GOAL_MAX_ACTIVE_TIME_MS,
        category: "goal",
        tags_json: r#"["goal","budget","time"]"#,
        value_type: "integer",
        default_value_json: "0",
        description: "新目标默认活跃时间预算（毫秒）；0 表示不限制（上限 604800000）",
        constraints_json: r#"{"min":0,"max":604800000}"#,
        is_secret_ref: false,
    },
];
