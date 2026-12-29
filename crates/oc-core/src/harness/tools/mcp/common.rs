//! MCP 工具共享辅助：服务器解析、错误映射与工具注册。

use std::sync::Arc;

use crate::harness::mcp::{McpClientManager, McpError};
use crate::harness::tools::{ToolError, ToolRegistry};

use super::get_prompt::GetMcpPromptTool;
use super::list_prompts::ListMcpPromptsTool;
use super::list_resource_templates::ListMcpResourceTemplatesTool;
use super::list_resources::ListMcpResourcesTool;
use super::read_resource::ReadMcpResourceTool;

/// 解析目标服务器列表：显式指定必须存在；省略时返回全部已配置服务器。
pub(super) fn resolve_servers(
    manager: &Arc<dyn McpClientManager>,
    server: Option<&str>,
) -> Result<Vec<String>, ToolError> {
    let configured = manager.server_names();
    let requested = server.map(str::trim).filter(|value| !value.is_empty());
    match requested {
        Some(name) => {
            if configured.iter().any(|item| item == name) {
                Ok(vec![name.to_owned()])
            } else {
                let available = if configured.is_empty() {
                    "(无)".to_owned()
                } else {
                    configured.join(", ")
                };
                Err(ToolError::InvalidArguments(format!(
                    "MCP 服务器不存在：{name}（已配置：{available}）"
                )))
            }
        }
        None if configured.is_empty() => Err(ToolError::InvalidArguments(
            "未配置任何 MCP 服务器".to_owned(),
        )),
        None => Ok(configured),
    }
}

/// 把 MCP 错误映射为工具错误。
pub(super) fn map_mcp_error(error: McpError) -> ToolError {
    match error {
        McpError::Cancelled => ToolError::Cancelled,
        other => ToolError::Mcp(other.to_string()),
    }
}

/// 注册 5 个 MCP 资源/提示词工具到统一工具注册表。
pub fn register_mcp_resource_tools(
    registry: &dyn ToolRegistry,
    manager: Arc<dyn McpClientManager>,
) {
    registry.register(Arc::new(ListMcpResourcesTool::new(&manager)));
    registry.register(Arc::new(ListMcpResourceTemplatesTool::new(&manager)));
    registry.register(Arc::new(ReadMcpResourceTool::new(&manager)));
    registry.register(Arc::new(ListMcpPromptsTool::new(&manager)));
    registry.register(Arc::new(GetMcpPromptTool::new(&manager)));
}
