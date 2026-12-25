//! v4 配置种子：Provider 协议、系统提示、Agent 预算、工具读取限额与 MCP 配置。

use super::config::SeedConfig;

pub(crate) fn v4_seeds() -> Vec<SeedConfig> {
    let mut seeds = v4_provider_seeds();
    seeds.extend(v4_harness_seeds());
    seeds.extend(v4_tools_mcp_seeds());
    seeds
}

fn v4_provider_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "provider.protocol",
            category: "provider",
            tags_json: r#"["provider","protocol"]"#,
            value_type: "enum",
            default_value_json: r#""openai_chat""#,
            description: "模型协议适配器：openai_chat、openai_responses 或 anthropic_messages",
            constraints_json: r#"{"allowed_values":["openai_chat","openai_responses","anthropic_messages"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.openai.base_url",
            category: "provider",
            tags_json: r#"["provider","openai"]"#,
            value_type: "string",
            default_value_json: r#""https://api.openai.com/v1""#,
            description: "OpenAI Chat/Responses 协议 base URL",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.anthropic.base_url",
            category: "provider",
            tags_json: r#"["provider","anthropic"]"#,
            value_type: "string",
            default_value_json: r#""https://api.anthropic.com""#,
            description: "Anthropic Messages 协议 base URL",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.anthropic.api_key",
            category: "provider",
            tags_json: r#"["provider","credential"]"#,
            value_type: "credential_ref",
            default_value_json: r#""""#,
            description: "Anthropic API Key 的凭据引用（禁止明文）",
            constraints_json: "{}",
            is_secret_ref: true,
        },
    ]
}

fn v4_harness_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "harness.system_prompt",
            category: "harness",
            tags_json: r#"["prompt","system"]"#,
            value_type: "string",
            default_value_json: r#""你是 OpenCreative 的本地编码助手。请先理解工作区，再使用工具完成任务；修改文件前优先阅读相关代码，并在完成后如实报告结果。""#,
            description: "每次模型请求注入的系统提示词",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "agent.max_model_calls",
            category: "harness",
            tags_json: r#"["agent","budget"]"#,
            value_type: "integer",
            default_value_json: "16",
            description: "单次 Agent run 允许的最大模型调用次数",
            constraints_json: r#"{"min":1,"max":256}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.max_compaction_input_chars",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "65536",
            description: "生成压缩摘要时传给模型的最大字符数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
    ]
}

fn v4_tools_mcp_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "tools.max_file_read_bytes",
            category: "tools",
            tags_json: r#"["tools","filesystem"]"#,
            value_type: "integer",
            default_value_json: "262144",
            description: "单次读取文件的最大字节数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.max_list_entries",
            category: "tools",
            tags_json: r#"["tools","filesystem"]"#,
            value_type: "integer",
            default_value_json: "1000",
            description: "单次目录列举的最大条目数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "mcp.servers",
            category: "extension",
            tags_json: r#"["mcp","extensions"]"#,
            value_type: "json",
            default_value_json: "[]",
            description: "MCP 服务器配置列表（名称、传输方式与启动参数）",
            constraints_json: "{}",
            is_secret_ref: false,
        },
    ]
}
