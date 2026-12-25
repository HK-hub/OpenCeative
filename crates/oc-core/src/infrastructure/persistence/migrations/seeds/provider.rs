//! 基线种子：模型 Provider 协议/端点/凭据引用与 MCP 配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_MCP_SERVERS, KEY_PROVIDER_ANTHROPIC_API_KEY, KEY_PROVIDER_ANTHROPIC_BASE_URL,
    KEY_PROVIDER_OPENAI_API_KEY, KEY_PROVIDER_OPENAI_BASE_URL, KEY_PROVIDER_PROTOCOL,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 6] = [
    SeedConfig {
        key: KEY_PROVIDER_OPENAI_API_KEY,
        category: "provider",
        tags_json: r#"["provider","credential"]"#,
        value_type: "credential_ref",
        default_value_json: r#""""#,
        description: "OpenAI 兼容端点 API Key 的凭据引用（禁止明文）",
        constraints_json: "{}",
        is_secret_ref: true,
    },
    SeedConfig {
        key: KEY_PROVIDER_PROTOCOL,
        category: "provider",
        tags_json: r#"["provider","protocol"]"#,
        value_type: "enum",
        default_value_json: r#""openai_chat""#,
        description: "模型协议适配器：openai_chat、openai_responses 或 anthropic_messages",
        constraints_json: r#"{"allowed_values":["openai_chat","openai_responses","anthropic_messages"]}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_PROVIDER_OPENAI_BASE_URL,
        category: "provider",
        tags_json: r#"["provider","openai"]"#,
        value_type: "string",
        default_value_json: r#""https://api.openai.com/v1""#,
        description: "OpenAI Chat/Responses 协议 base URL",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_PROVIDER_ANTHROPIC_BASE_URL,
        category: "provider",
        tags_json: r#"["provider","anthropic"]"#,
        value_type: "string",
        default_value_json: r#""https://api.anthropic.com""#,
        description: "Anthropic Messages 协议 base URL",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_PROVIDER_ANTHROPIC_API_KEY,
        category: "provider",
        tags_json: r#"["provider","credential"]"#,
        value_type: "credential_ref",
        default_value_json: r#""""#,
        description: "Anthropic API Key 的凭据引用（禁止明文）",
        constraints_json: "{}",
        is_secret_ref: true,
    },
    SeedConfig {
        key: KEY_MCP_SERVERS,
        category: "extension",
        tags_json: r#"["mcp","extensions"]"#,
        value_type: "json",
        default_value_json: "[]",
        description: "MCP 服务器配置列表（名称、传输方式与启动参数）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
];
