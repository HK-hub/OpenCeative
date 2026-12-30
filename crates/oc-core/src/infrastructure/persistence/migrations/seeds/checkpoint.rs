//! 基线种子：会话检查点与工作区快照配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_CHECKPOINT_CAPTURE_ON_TURN_START, KEY_CHECKPOINT_ENABLED, KEY_CHECKPOINT_EXCLUDE_GLOBS,
    KEY_CHECKPOINT_INCLUDE_IGNORED_FILES, KEY_CHECKPOINT_MAX_FILE_BYTES, KEY_CHECKPOINT_MAX_FILES,
    KEY_CHECKPOINT_MAX_TOTAL_BYTES, KEY_CHECKPOINT_OPERATION_TIMEOUT_MS,
    KEY_CHECKPOINT_RETENTION_COUNT,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 9] = [
    SeedConfig {
        key: KEY_CHECKPOINT_ENABLED,
        category: "checkpoint",
        tags_json: r#"["checkpoint","harness"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用会话检查点自动/手动捕获与恢复",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_CAPTURE_ON_TURN_START,
        category: "checkpoint",
        tags_json: r#"["checkpoint","turn"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否在每个 turn 开始前自动捕获检查点",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_INCLUDE_IGNORED_FILES,
        category: "checkpoint",
        tags_json: r#"["checkpoint","workspace"]"#,
        value_type: "boolean",
        default_value_json: "false",
        description: "工作区快照是否包含受 .gitignore/.ignore 忽略的文件",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_EXCLUDE_GLOBS,
        category: "checkpoint",
        tags_json: r#"["checkpoint","workspace","glob"]"#,
        value_type: "string_list",
        default_value_json: r#"[".git/**",".opencreative/**","**/node_modules/**","**/target/**"]"#,
        description: "工作区快照与恢复排除的相对路径 glob 列表",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_MAX_FILES,
        category: "checkpoint",
        tags_json: r#"["checkpoint","budget"]"#,
        value_type: "integer",
        default_value_json: "20000",
        description: "单次工作区快照最大文件数（1..=200000），超限整次快照失败",
        constraints_json: r#"{"min":1,"max":200000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_MAX_FILE_BYTES,
        category: "checkpoint",
        tags_json: r#"["checkpoint","budget"]"#,
        value_type: "integer",
        default_value_json: "2097152",
        description: "单文件最大字节数（1024..=67108864），超限单文件跳过",
        constraints_json: r#"{"min":1024,"max":67108864}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_MAX_TOTAL_BYTES,
        category: "checkpoint",
        tags_json: r#"["checkpoint","budget"]"#,
        value_type: "integer",
        default_value_json: "67108864",
        description: "单次工作区快照总字节数上限（1048576..=1073741824）",
        constraints_json: r#"{"min":1048576,"max":1073741824}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_RETENTION_COUNT,
        category: "checkpoint",
        tags_json: r#"["checkpoint","retention"]"#,
        value_type: "integer",
        default_value_json: "100",
        description: "单会话保留的检查点上限（1..=1000）",
        constraints_json: r#"{"min":1,"max":1000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CHECKPOINT_OPERATION_TIMEOUT_MS,
        category: "checkpoint",
        tags_json: r#"["checkpoint","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "30000",
        description: "检查点快照/恢复操作超时毫秒数（1000..=300000）",
        constraints_json: r#"{"min":1000,"max":300000}"#,
        is_secret_ref: false,
    },
];
