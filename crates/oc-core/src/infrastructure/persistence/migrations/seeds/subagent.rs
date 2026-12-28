//! 基线种子：子代理开关、嵌套深度、并发、模型调用预算与等待上限。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_SUBAGENT_ENABLED, KEY_SUBAGENT_MAX_CONCURRENT, KEY_SUBAGENT_MAX_DEPTH,
    KEY_SUBAGENT_MAX_MODEL_CALLS, KEY_SUBAGENT_MAX_WAIT_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 5] = [
    SeedConfig {
        key: KEY_SUBAGENT_ENABLED,
        category: "subagent",
        tags_json: r#"["subagent","delegation"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用子代理委派与管理工具（subagent/subagent_list/subagent_wait/subagent_kill）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SUBAGENT_MAX_DEPTH,
        category: "subagent",
        tags_json: r#"["subagent","delegation","limit"]"#,
        value_type: "integer",
        default_value_json: "1",
        description: "子代理嵌套委派深度上限（0 禁止委派；默认 1 表示子代理不可再委派）",
        constraints_json: r#"{"min":0,"max":16}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SUBAGENT_MAX_CONCURRENT,
        category: "subagent",
        tags_json: r#"["subagent","concurrency","limit"]"#,
        value_type: "integer",
        default_value_json: "4",
        description: "同时运行的子代理数量上限",
        constraints_json: r#"{"min":1,"max":16}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SUBAGENT_MAX_MODEL_CALLS,
        category: "subagent",
        tags_json: r#"["subagent","budget","limit"]"#,
        value_type: "integer",
        default_value_json: "16",
        description: "单个子代理 run 的模型调用次数上限（与 agent.max_model_calls 取较小值）",
        constraints_json: r#"{"min":1,"max":64}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_SUBAGENT_MAX_WAIT_MS,
        category: "subagent",
        tags_json: r#"["subagent","timeout","limit"]"#,
        value_type: "duration_ms",
        default_value_json: "30000",
        description: "单次 subagent_wait 等待后台子代理的上限（毫秒）",
        constraints_json: r#"{"min":100,"max":600000}"#,
        is_secret_ref: false,
    },
];
