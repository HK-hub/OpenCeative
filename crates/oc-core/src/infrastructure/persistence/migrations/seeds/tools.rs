//! 基线种子：命令/文件工具限额与 Web Fetch 配置。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_TOOLS_COMMAND_TIMEOUT_MS, KEY_TOOLS_MAX_FILE_READ_BYTES, KEY_TOOLS_MAX_LIST_ENTRIES,
    KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS, KEY_TOOLS_WEB_FETCH_MAX_BYTES, KEY_TOOLS_WEB_FETCH_MAX_CHARS,
    KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS, KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
    KEY_TOOLS_WEB_FETCH_USER_AGENT,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 9] = [
    SeedConfig {
        key: KEY_TOOLS_COMMAND_TIMEOUT_MS,
        category: "tools",
        tags_json: r#"["tools","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "120000",
        description: "单条命令默认超时时间（毫秒）",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_MAX_TOOL_OUTPUT_CHARS,
        category: "tools",
        tags_json: r#"["tools","context"]"#,
        value_type: "integer",
        default_value_json: "32768",
        description: "工具输出进入上下文前的最大字符数",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_MAX_FILE_READ_BYTES,
        category: "tools",
        tags_json: r#"["tools","filesystem"]"#,
        value_type: "integer",
        default_value_json: "262144",
        description: "单次读取文件的最大字节数",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_MAX_LIST_ENTRIES,
        category: "tools",
        tags_json: r#"["tools","filesystem"]"#,
        value_type: "integer",
        default_value_json: "1000",
        description: "单次目录列举的最大条目数",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_WEB_FETCH_TIMEOUT_MS,
        category: "tools",
        tags_json: r#"["tools","web","fetch","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "30000",
        description: "网页抓取总超时时间（毫秒）",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_WEB_FETCH_MAX_BYTES,
        category: "tools",
        tags_json: r#"["tools","web","fetch","limit"]"#,
        value_type: "integer",
        default_value_json: "5000000",
        description: "网页抓取响应体最大字节数",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_WEB_FETCH_MAX_CHARS,
        category: "tools",
        tags_json: r#"["tools","web","fetch","limit"]"#,
        value_type: "integer",
        default_value_json: "100000",
        description: "网页抓取转换后输出最大字符数",
        constraints_json: r#"{"min":1}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_WEB_FETCH_MAX_REDIRECTS,
        category: "tools",
        tags_json: r#"["tools","web","fetch","security"]"#,
        value_type: "integer",
        default_value_json: "10",
        description: "网页抓取允许的最大重定向次数",
        constraints_json: r#"{"min":0,"max":50}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_TOOLS_WEB_FETCH_USER_AGENT,
        category: "tools",
        tags_json: r#"["tools","web","fetch"]"#,
        value_type: "string",
        default_value_json: r#""OpenCreative/0.1 (+https://github.com/HK-hub/OpenCeative)""#,
        description: "网页抓取请求使用的 User-Agent",
        constraints_json: r#"{"max_length":512}"#,
        is_secret_ref: false,
    },
];
