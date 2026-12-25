//! v3 初始配置种子：执行环境、上下文压缩、工具限额与 OpenAI 凭据引用。

use super::config::SeedConfig;

pub(crate) fn v3_seeds() -> Vec<SeedConfig> {
    let mut seeds = v3_execution_seeds();
    seeds.extend(v3_harness_context_seeds());
    seeds.extend(v3_harness_model_seeds());
    seeds.extend(v3_tool_provider_seeds());
    seeds
}

fn v3_execution_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "execution.environment",
            category: "execution",
            tags_json: r#"["execution","sandbox","security"]"#,
            value_type: "enum",
            default_value_json: r#""native""#,
            description: "执行环境：native 在真实本机环境执行；sandboxed 在受控沙箱环境执行",
            constraints_json: r#"{"allowed_values":["native","sandboxed"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "execution.sandbox.filesystem",
            category: "execution",
            tags_json: r#"["sandbox","filesystem"]"#,
            value_type: "enum",
            default_value_json: r#""workspace_write""#,
            description: "沙箱环境文件系统档位（仅 sandboxed 生效）",
            constraints_json: r#"{"allowed_values":["read_only","workspace_write","full_access"]}"#,
            is_secret_ref: false,
        },
    ]
}

fn v3_harness_context_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "harness.auto_compact",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "boolean",
            default_value_json: "true",
            description: "是否在模型上下文接近阈值时自动压缩",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.context_window_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "128000",
            description: "模型上下文窗口估算上限",
            constraints_json: r#"{"min":1024}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.reserve_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "16000",
            description: "为模型输出预留的 token 预算",
            constraints_json: r#"{"min":0}"#,
            is_secret_ref: false,
        },
    ]
}

fn v3_harness_model_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "harness.keep_recent_tokens",
            category: "harness",
            tags_json: r#"["context","compaction"]"#,
            value_type: "integer",
            default_value_json: "20000",
            description: "压缩时保留最近消息的 token 预算",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "harness.default_model",
            category: "harness",
            tags_json: r#"["provider","model"]"#,
            value_type: "string",
            default_value_json: r#""gpt-4o-mini""#,
            description: "默认模型标识",
            constraints_json: "{}",
            is_secret_ref: false,
        },
    ]
}

fn v3_tool_provider_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: "tools.command_timeout_ms",
            category: "tools",
            tags_json: r#"["tools","timeout"]"#,
            value_type: "duration_ms",
            default_value_json: "120000",
            description: "单条命令默认超时时间（毫秒）",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "tools.max_tool_output_chars",
            category: "tools",
            tags_json: r#"["tools","context"]"#,
            value_type: "integer",
            default_value_json: "32768",
            description: "工具输出进入上下文前的最大字符数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: "provider.openai.api_key",
            category: "provider",
            tags_json: r#"["provider","credential"]"#,
            value_type: "credential_ref",
            default_value_json: r#""""#,
            description: "OpenAI 兼容端点 API Key 的凭据引用（禁止明文）",
            constraints_json: "{}",
            is_secret_ref: true,
        },
    ]
}
