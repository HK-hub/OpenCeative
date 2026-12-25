//! MCP 工具发现并注册到统一工具注册表。

use std::collections::BTreeSet;
use std::sync::Arc;

use crate::harness::mcp::{McpError, mcp_tool_name};
use crate::harness::tools::ToolRegistry;

use super::ports::McpClientManager;
use crate::harness::mcp::McpToolAdapter;

/// 发现指定服务器工具并注册到统一工具注册表。
pub async fn register_mcp_tools(
    registry: &dyn ToolRegistry,
    manager: Arc<dyn McpClientManager>,
    servers: &[String],
) -> Result<Vec<String>, McpError> {
    let mut registered = Vec::new();
    for server in servers {
        let descriptors = manager.list_tools(server).await?;
        let mut seen_names = BTreeSet::new();
        for descriptor in descriptors {
            let full_name = mcp_tool_name(server, &descriptor.name);
            if !seen_names.insert(full_name.clone()) || registry.get(&full_name).is_some() {
                return Err(McpError::ToolConflict(full_name));
            }
            let adapter = McpToolAdapter::new(
                server.clone(),
                descriptor,
                full_name.clone(),
                Arc::clone(&manager),
            );
            registry.register(Arc::new(adapter));
            registered.push(full_name);
        }
    }
    Ok(registered)
}
