//! 基线种子：持久化消息队列（Inbox）配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_INBOX_AUTO_START_ON_CONTROLLER_CLAIM, KEY_INBOX_MAX_ATTACHMENTS,
    KEY_INBOX_MAX_CONTENT_CHARS, KEY_INBOX_MAX_PENDING_ITEMS, KEY_INBOX_MAX_TERMINAL_ITEMS,
    KEY_INBOX_REQUIRE_CONTROLLER,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 6] = [
    SeedConfig {
        key: KEY_INBOX_MAX_PENDING_ITEMS,
        category: "inbox",
        tags_json: r#"["inbox","limit"]"#,
        value_type: "integer",
        default_value_json: "100",
        description: "单会话 Inbox 最大 pending 项数（1..=1000）",
        constraints_json: r#"{"min":1,"max":1000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_INBOX_MAX_CONTENT_CHARS,
        category: "inbox",
        tags_json: r#"["inbox","limit"]"#,
        value_type: "integer",
        default_value_json: "100000",
        description: "Inbox 单条消息最大字符数（1..=1000000）",
        constraints_json: r#"{"min":1,"max":1000000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_INBOX_MAX_ATTACHMENTS,
        category: "inbox",
        tags_json: r#"["inbox","limit"]"#,
        value_type: "integer",
        default_value_json: "16",
        description: "Inbox 单条消息最大附件数（0..=64）",
        constraints_json: r#"{"min":0,"max":64}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_INBOX_REQUIRE_CONTROLLER,
        category: "inbox",
        tags_json: r#"["inbox","controller"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "自动推进队列前是否要求会话存在有效 controller",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_INBOX_AUTO_START_ON_CONTROLLER_CLAIM,
        category: "inbox",
        tags_json: r#"["inbox","controller"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "客户端 claim controller 后是否自动唤醒 pending 队列",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_INBOX_MAX_TERMINAL_ITEMS,
        category: "inbox",
        tags_json: r#"["inbox","retention"]"#,
        value_type: "integer",
        default_value_json: "500",
        description: "每会话保留的终态 Inbox 行数量（0..=10000）",
        constraints_json: r#"{"min":0,"max":10000}"#,
        is_secret_ref: false,
    },
];
