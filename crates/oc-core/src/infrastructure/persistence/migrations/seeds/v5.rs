//! v5 配置种子：Web Fetch/Search 的预算、重定向上限、端点与凭据引用。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TOOLS_WEB_FETCH_MAX_BYTES, KEY_TOOLS_WEB_FETCH_MAX_CHARS,
    KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
    KEY_TOOLS_WEB_FETCH_USER_AGENT, KEY_TOOLS_WEB_SEARCH_API_KEY, KEY_TOOLS_WEB_SEARCH_BASE_URL,
    KEY_TOOLS_WEB_SEARCH_MAX_RESULTS, KEY_TOOLS_WEB_SEARCH_PROVIDER,
    KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
};

const CATEGORY_TOOLS: &str = "tools";

pub(crate) fn v5_seeds() -> Vec<SeedConfig> {
    let mut seeds = v5_fetch_seeds();
    seeds.extend(v5_search_seeds());
    seeds
}

fn v5_fetch_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","fetch","timeout"]"#,
            value_type: "duration_ms",
            default_value_json: "30000",
            description: "网页抓取总超时时间（毫秒）",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_FETCH_MAX_BYTES,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","fetch","limit"]"#,
            value_type: "integer",
            default_value_json: "5000000",
            description: "网页抓取响应体最大字节数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_FETCH_MAX_CHARS,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","fetch","limit"]"#,
            value_type: "integer",
            default_value_json: "100000",
            description: "网页抓取转换后输出最大字符数",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","fetch","security"]"#,
            value_type: "integer",
            default_value_json: "10",
            description: "网页抓取允许的最大重定向次数",
            constraints_json: r#"{"min":0,"max":50}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_FETCH_USER_AGENT,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","fetch"]"#,
            value_type: "string",
            default_value_json: r#""OpenCreative/0.1 (+https://github.com/HK-hub/OpenCeative)""#,
            description: "网页抓取请求使用的 User-Agent",
            constraints_json: r#"{"max_length":512}"#,
            is_secret_ref: false,
        },
    ]
}

fn v5_search_seeds() -> Vec<SeedConfig> {
    vec![
        SeedConfig {
            key: KEY_TOOLS_WEB_SEARCH_PROVIDER,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","search"]"#,
            value_type: "enum",
            default_value_json: r#""brave""#,
            description: "Web 搜索 provider 标识",
            constraints_json: r#"{"allowed_values":["brave"]}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_SEARCH_BASE_URL,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","search"]"#,
            value_type: "string",
            default_value_json: r#""https://api.search.brave.com/res/v1/web/search""#,
            description: "Web 搜索 API 端点 URL",
            constraints_json: "{}",
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_SEARCH_API_KEY,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","search","credential"]"#,
            value_type: "credential_ref",
            default_value_json: r#""credential:env/BRAVE_API_KEY""#,
            description: "Web 搜索 API Key 的凭据引用（禁止明文）",
            constraints_json: "{}",
            is_secret_ref: true,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_SEARCH_TIMEOUT_MS,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","search","timeout"]"#,
            value_type: "duration_ms",
            default_value_json: "30000",
            description: "Web 搜索总超时时间（毫秒）",
            constraints_json: r#"{"min":1}"#,
            is_secret_ref: false,
        },
        SeedConfig {
            key: KEY_TOOLS_WEB_SEARCH_MAX_RESULTS,
            category: CATEGORY_TOOLS,
            tags_json: r#"["tools","web","search","limit"]"#,
            value_type: "integer",
            default_value_json: "10",
            description: "Web 搜索最大返回结果数",
            constraints_json: r#"{"min":1,"max":20}"#,
            is_secret_ref: false,
        },
    ]
}
