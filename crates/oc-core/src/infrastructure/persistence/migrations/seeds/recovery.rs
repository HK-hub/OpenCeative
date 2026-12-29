//! 基线种子：错误恢复阈值与 fallback 模型。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_RECOVERY_ENABLED, KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS, KEY_RECOVERY_FALLBACK_MODELS,
    KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS, KEY_RECOVERY_MAX_STREAM_RETRIES,
    KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD, KEY_RECOVERY_RETRY_BASE_DELAY_MS,
    KEY_RECOVERY_RETRY_MAX_DELAY_MS, KEY_RECOVERY_TOOL_FAILURE_THRESHOLD,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 9] = [
    SeedConfig {
        key: KEY_RECOVERY_ENABLED,
        category: "recovery",
        tags_json: r#"["recovery","harness"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用 Harness 级错误恢复（输出截断、上下文压缩、过载 fallback、流中断与工具失败环）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_ESCALATED_MAX_OUTPUT_TOKENS,
        category: "recovery",
        tags_json: r#"["recovery","tokens","output"]"#,
        value_type: "integer",
        default_value_json: "64000",
        description: "输出截断首次升级的 token 上限（1024..=1000000）",
        constraints_json: r#"{"min":1024,"max":1000000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_MAX_OUTPUT_CONTINUATIONS,
        category: "recovery",
        tags_json: r#"["recovery","tokens","continuation"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "输出截断后的最大续写次数（0..=10）",
        constraints_json: r#"{"min":0,"max":10}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_OVERLOAD_FALLBACK_THRESHOLD,
        category: "recovery",
        tags_json: r#"["recovery","provider","overload"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "连续 529 过载尝试达到该阈值后切换 fallback 模型（1..=10）",
        constraints_json: r#"{"min":1,"max":10}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_FALLBACK_MODELS,
        category: "recovery",
        tags_json: r#"["recovery","provider","model"]"#,
        value_type: "string_list",
        default_value_json: "[]",
        description: "过载 fallback 模型列表；按顺序尝试，空数组表示不切换模型",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_TOOL_FAILURE_THRESHOLD,
        category: "recovery",
        tags_json: r#"["recovery","tools","loop"]"#,
        value_type: "integer",
        default_value_json: "3",
        description: "同一工具参数连续失败达到该阈值后终止 turn（1..=10）",
        constraints_json: r#"{"min":1,"max":10}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_MAX_STREAM_RETRIES,
        category: "recovery",
        tags_json: r#"["recovery","provider","stream"]"#,
        value_type: "integer",
        default_value_json: "2",
        description: "流在完成前中断时的最大恢复次数（0..=10）",
        constraints_json: r#"{"min":0,"max":10}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_RETRY_BASE_DELAY_MS,
        category: "recovery",
        tags_json: r#"["recovery","retry"]"#,
        value_type: "duration_ms",
        default_value_json: "500",
        description: "恢复重试基础延迟（50..=600000 毫秒）",
        constraints_json: r#"{"min":50,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_RECOVERY_RETRY_MAX_DELAY_MS,
        category: "recovery",
        tags_json: r#"["recovery","retry"]"#,
        value_type: "duration_ms",
        default_value_json: "32000",
        description: "恢复重试最大延迟（1000..=600000 毫秒，且不小于基础延迟）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
];
