//! 基线种子：多进程 worker 租约 TTL 与续约间隔。

use super::config::SeedConfig;
use crate::config_system::{KEY_LEASE_RENEW_INTERVAL_MS, KEY_LEASE_TTL_MS};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 2] = [
    SeedConfig {
        key: KEY_LEASE_TTL_MS,
        category: "runtime",
        tags_json: r#"["lease","worker","runtime"]"#,
        value_type: "integer",
        default_value_json: "30000",
        description: "多进程 worker 租约 TTL（毫秒，1000..=600000）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_LEASE_RENEW_INTERVAL_MS,
        category: "runtime",
        tags_json: r#"["lease","worker","runtime"]"#,
        value_type: "integer",
        default_value_json: "10000",
        description: "多进程 worker 租约续约间隔（毫秒，200..=300000，且必须小于 TTL）",
        constraints_json: r#"{"min":200,"max":300000}"#,
        is_secret_ref: false,
    },
];
