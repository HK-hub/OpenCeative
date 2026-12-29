//! 基线种子：Outbox 投递 worker 的开关、轮询、批量与重试退避配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_OUTBOX_BATCH_SIZE, KEY_OUTBOX_ENABLED, KEY_OUTBOX_MAX_ATTEMPTS,
    KEY_OUTBOX_POLL_INTERVAL_MS, KEY_OUTBOX_RETRY_BASE_DELAY_MS, KEY_OUTBOX_RETRY_MAX_DELAY_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 6] = [
    SeedConfig {
        key: KEY_OUTBOX_ENABLED,
        category: "outbox",
        tags_json: r#"["outbox","delivery","worker"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启动 Outbox 后台投递 worker",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_OUTBOX_POLL_INTERVAL_MS,
        category: "outbox",
        tags_json: r#"["outbox","delivery","worker"]"#,
        value_type: "duration_ms",
        default_value_json: "1000",
        description: "Outbox worker 轮询间隔（100..=60000 毫秒）",
        constraints_json: r#"{"min":100,"max":60000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_OUTBOX_BATCH_SIZE,
        category: "outbox",
        tags_json: r#"["outbox","delivery","limit"]"#,
        value_type: "integer",
        default_value_json: "32",
        description: "单次 Outbox 批处理事件数量上限（1..=500）",
        constraints_json: r#"{"min":1,"max":500}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_OUTBOX_MAX_ATTEMPTS,
        category: "outbox",
        tags_json: r#"["outbox","delivery","retry"]"#,
        value_type: "integer",
        default_value_json: "5",
        description: "单条 Outbox 事件最大投递尝试次数（1..=20），达到后进入死信",
        constraints_json: r#"{"min":1,"max":20}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_OUTBOX_RETRY_BASE_DELAY_MS,
        category: "outbox",
        tags_json: r#"["outbox","delivery","retry"]"#,
        value_type: "duration_ms",
        default_value_json: "500",
        description: "Outbox 指数退避基础延迟（50..=60000 毫秒）",
        constraints_json: r#"{"min":50,"max":60000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_OUTBOX_RETRY_MAX_DELAY_MS,
        category: "outbox",
        tags_json: r#"["outbox","delivery","retry"]"#,
        value_type: "duration_ms",
        default_value_json: "30000",
        description: "Outbox 指数退避最大延迟（1000..=600000 毫秒，且不小于基础延迟）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
];
