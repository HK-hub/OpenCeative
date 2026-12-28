//! 基线种子：Agent Teams 开关、配额、消息限制与 shutdown/plan 协议配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TEAM_AUTO_CLAIM_TASKS, KEY_TEAM_ENABLED, KEY_TEAM_IDLE_POLL_MS, KEY_TEAM_MAX_MEMBERS,
    KEY_TEAM_MAX_MESSAGE_CHARS, KEY_TEAM_MAX_MODEL_CALLS, KEY_TEAM_PERMISSION_BUBBLING,
    KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS, KEY_TEAM_SHUTDOWN_GRACE_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 9] = [
    SeedConfig {
        key: KEY_TEAM_ENABLED,
        category: "team",
        tags_json: r#"["team","agents"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否启用 Agent Teams 工具（spawn/send/inbox/list/shutdown/plan）与队友 worker",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MEMBERS,
        category: "team",
        tags_json: r#"["team","limit"]"#,
        value_type: "integer",
        default_value_json: "8",
        description: "单个团队允许的队友数量上限（1..=16，不含 lead）",
        constraints_json: r#"{"min":1,"max":16}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MODEL_CALLS,
        category: "team",
        tags_json: r#"["team","budget","limit"]"#,
        value_type: "integer",
        default_value_json: "16",
        description: "单个队友每轮 turn 的模型调用次数上限（1..=64，与 agent.max_model_calls 取较小值）",
        constraints_json: r#"{"min":1,"max":64}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_MAX_MESSAGE_CHARS,
        category: "team",
        tags_json: r#"["team","message","limit"]"#,
        value_type: "integer",
        default_value_json: "16000",
        description: "团队邮箱单条消息最大字符数（256..=65536）",
        constraints_json: r#"{"min":256,"max":65536}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_PERMISSION_BUBBLING,
        category: "team",
        tags_json: r#"["team","permission","approval"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否把 teammate 的权限审批请求冒泡到 lead 会话的人类审批通道",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_SHUTDOWN_GRACE_MS,
        category: "team",
        tags_json: r#"["team","shutdown","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "30000",
        description: "协作式关闭等待 teammate 响应的宽限毫秒数（100..=600000）",
        constraints_json: r#"{"min":100,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_PLAN_APPROVAL_TIMEOUT_MS,
        category: "team",
        tags_json: r#"["team","plan","approval","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "600000",
        description: "计划审批请求的有效期毫秒数（100..=3600000）",
        constraints_json: r#"{"min":100,"max":3600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_AUTO_CLAIM_TASKS,
        category: "team",
        tags_json: r#"["team","task","autonomous"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "teammate 空闲时是否自动扫描并认领任务板上可执行的任务",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TEAM_IDLE_POLL_MS,
        category: "team",
        tags_json: r#"["team","task","interval"]"#,
        value_type: "duration_ms",
        default_value_json: "5000",
        description: "teammate 空闲时轮询邮箱与任务板的间隔毫秒数（100..=60000）",
        constraints_json: r#"{"min":100,"max":60000}"#,
        is_secret_ref: false,
    },
];
