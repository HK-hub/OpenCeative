//! 基线种子：Sidecar 握手/请求超时、自动重启次数与退避。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_SIDECAR_HANDSHAKE_TIMEOUT_MS, KEY_SIDECAR_MAX_RESTARTS, KEY_SIDECAR_REQUEST_TIMEOUT_MS,
    KEY_SIDECAR_RESTART_BACKOFF_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 4] = [
    SeedConfig {
        key: KEY_SIDECAR_HANDSHAKE_TIMEOUT_MS,
        category: "sidecar",
        tags_json: r#"["sidecar","timeout"]"#,
        value_type: "integer",
        default_value_json: "10000",
        description: "Sidecar initialize 握手超时（毫秒，1..=120000）",
        constraints_json: r#"{"min":1,"max":120000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SIDECAR_REQUEST_TIMEOUT_MS,
        category: "sidecar",
        tags_json: r#"["sidecar","timeout"]"#,
        value_type: "integer",
        default_value_json: "30000",
        description: "Sidecar 单次请求超时（毫秒，1..=600000）",
        constraints_json: r#"{"min":1,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SIDECAR_MAX_RESTARTS,
        category: "sidecar",
        tags_json: r#"["sidecar","restart","limit"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "Sidecar 进程退出后的最大自动重启次数（0..=10）",
        constraints_json: r#"{"min":0,"max":10}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SIDECAR_RESTART_BACKOFF_MS,
        category: "sidecar",
        tags_json: r#"["sidecar","restart","timeout"]"#,
        value_type: "integer",
        default_value_json: "250",
        description: "Sidecar 自动重启前退避（毫秒，0..=10000）",
        constraints_json: r#"{"min":0,"max":10000}"#,
        is_secret_ref: false,
    },
];
