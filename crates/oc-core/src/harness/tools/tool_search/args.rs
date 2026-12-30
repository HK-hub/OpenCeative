//! `tool_search` 参数解析与 JSON Schema。

use serde::Deserialize;
use serde_json::{Value, json};

use super::constants::{MAX_LIMIT, MAX_QUERY_CHARS, QUERY_DESCRIPTION};

/// `tool_search` 输入参数。
#[derive(Debug, Deserialize)]
pub(super) struct ToolSearchArgs {
    /// 查询文本（精确选择、MCP 前缀或关键词）。
    pub query: String,
    /// 可选最大返回数量。
    #[serde(default)]
    pub limit: Option<usize>,
}

/// 构造工具参数 JSON Schema。
pub(super) fn parameters_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "query": {
                "type": "string",
                "minLength": 1,
                "maxLength": MAX_QUERY_CHARS,
                "description": QUERY_DESCRIPTION
            },
            "limit": {
                "type": "integer",
                "minimum": 1,
                "maximum": MAX_LIMIT,
                "description": "最多返回的延迟工具数量；默认使用配置 tools.tool_search_default_limit"
            }
        },
        "required": ["query"],
        "additionalProperties": false
    })
}
