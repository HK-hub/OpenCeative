//! 基线种子：TUI `!` 用户 Shell 模式配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_SHELL_ENABLED, KEY_SHELL_MAX_COMMAND_CHARS, KEY_SHELL_MAX_CONCURRENT_PER_SESSION,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 3] = [
    SeedConfig {
        key: KEY_SHELL_ENABLED,
        category: "shell",
        tags_json: r#"["shell","tui","safety"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否允许 TUI `!` 用户 Shell 模式（仍受统一策略、审批与执行环境约束）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SHELL_MAX_COMMAND_CHARS,
        category: "shell",
        tags_json: r#"["shell","validation"]"#,
        value_type: "integer",
        default_value_json: "16000",
        description: "单条用户 Shell 命令允许的最大字符数（1..=64000）",
        constraints_json: r#"{"min":1,"max":64000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SHELL_MAX_CONCURRENT_PER_SESSION,
        category: "shell",
        tags_json: r#"["shell","concurrency"]"#,
        value_type: "integer",
        default_value_json: "1",
        description: "单个会话同时运行的 Shell 命令数量上限（1..=4）",
        constraints_json: r#"{"min":1,"max":4}"#,
        is_secret_ref: false,
    },
];
