//! 基线种子：Cron 调度开关、上限、并发、TTL、轮询与补跑策略。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_CRON_CATCH_UP, KEY_CRON_ENABLED, KEY_CRON_MAX_AGE_DAYS, KEY_CRON_MAX_CONCURRENT,
    KEY_CRON_MAX_SCHEDULES, KEY_CRON_POLL_INTERVAL_MS, KEY_CRON_UNATTENDED_APPROVAL,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 7] = [
    SeedConfig {
        key: KEY_CRON_ENABLED,
        category: "cron",
        tags_json: r#"["cron","scheduler"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用定时任务工具（cron_create/cron_list/cron_delete）与调度 worker",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_MAX_SCHEDULES,
        category: "cron",
        tags_json: r#"["cron","limit"]"#,
        value_type: "integer",
        default_value_json: "50",
        description: "活跃定时任务全局数量上限（1..=200）",
        constraints_json: r#"{"min":1,"max":200}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_MAX_CONCURRENT,
        category: "cron",
        tags_json: r#"["cron","concurrency","limit"]"#,
        value_type: "integer",
        default_value_json: "2",
        description: "单次调度 tick 并发执行的定时任务上限（1..=8）",
        constraints_json: r#"{"min":1,"max":8}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_MAX_AGE_DAYS,
        category: "cron",
        tags_json: r#"["cron","expiry","limit"]"#,
        value_type: "integer",
        default_value_json: "30",
        description: "周期定时任务自动过期天数（0 表示不过期，最大 3650）",
        constraints_json: r#"{"min":0,"max":3650}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_POLL_INTERVAL_MS,
        category: "cron",
        tags_json: r#"["cron","scheduler","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "15000",
        description: "调度 worker 最大休眠间隔（毫秒，1000..=300000）；新增或外部修改的定时任务最长延迟该时间生效",
        constraints_json: r#"{"min":1000,"max":300000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_CATCH_UP,
        category: "cron",
        tags_json: r#"["cron","scheduler","recovery"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "停机恢复后是否补跑一次过期槽位（false 则直接跳到下一未来槽位）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_CRON_UNATTENDED_APPROVAL,
        category: "cron",
        tags_json: r#"["cron","approval","security"]"#,
        value_type: "enum",
        default_value_json: r#""deny""#,
        description: "Cron 无人值守 turn 的审批策略：inherit 沿用审批网关，deny 拒绝需审批工具（默认），allow 自动允许需审批工具",
        constraints_json: r#"{"allowed_values":["inherit","deny","allow"]}"#,
        is_secret_ref: false,
    },
];
