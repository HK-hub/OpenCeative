//! MCP 工具全局命名与非法字符清洗。

use super::constants::{MCP_TOOL_NAME_SEPARATOR, MCP_TOOL_PREFIX, SERVER_NAME_ALLOWED_EXTRA};

/// 生成 MCP 工具的全局名称 `mcp__<server>__<tool>`，并清洗非法字符。
pub fn mcp_tool_name(server: &str, tool: &str) -> String {
    format!(
        "{MCP_TOOL_PREFIX}{}{MCP_TOOL_NAME_SEPARATOR}{}",
        sanitize_tool_segment(server),
        sanitize_tool_segment(tool)
    )
}

fn sanitize_tool_segment(value: &str) -> String {
    value
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || SERVER_NAME_ALLOWED_EXTRA.contains(&character) {
                character
            } else {
                '_'
            }
        })
        .collect()
}
