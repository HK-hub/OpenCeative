//! 基线种子：配置化命令 Hook。

use super::config::SeedConfig;
use crate::config_system::KEY_HOOKS_COMMANDS;

pub(super) fn seeds() -> Vec<SeedConfig> {
    vec![SeedConfig {
        key: KEY_HOOKS_COMMANDS,
        category: "hooks",
        tags_json: r#"["hooks","commands","lifecycle"]"#,
        value_type: "json",
        default_value_json: "[]",
        description: "命令 Hook 配置数组：id、enabled、events、matcher、command(argv)、timeout_ms、cwd、env、failure_mode、max_output_bytes",
        constraints_json: "{}",
        is_secret_ref: false,
    }]
}
