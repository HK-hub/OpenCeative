//! `list_mcp_resources` 工具：列出 MCP 服务器资源元数据。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_MCP_CONTENT_NOTICE, check_cancelled, parse_arguments};
use super::common::{map_mcp_error, resolve_servers};
use crate::harness::mcp::{McpClientManager, McpResourceDescriptor};

#[derive(Debug, Clone, Deserialize)]
struct ListResourcesArgs {
    #[serde(default)]
    server: Option<String>,
}

/// 列出 MCP 资源元数据的只读工具。
pub struct ListMcpResourcesTool {
    manager: Arc<dyn McpClientManager>,
}

impl ListMcpResourcesTool {
    /// 使用 MCP 管理器端口创建工具。
    pub fn new(manager: &Arc<dyn McpClientManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for ListMcpResourcesTool {
    fn name(&self) -> &str {
        tool_names::LIST_MCP_RESOURCES
    }

    fn description(&self) -> &str {
        "列出 MCP 服务器提供的资源（URI、名称、MIME、大小与描述）。server 可选；省略时列出全部已配置服务器，单个服务器失败不会影响其他服务器。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"server": {"type": "string", "minLength": 1, "description": "可选 MCP 服务器名称；省略时列出全部已配置服务器"}},
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: true,
            mutating: false,
            network: true,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: ListResourcesArgs = parse_arguments(arguments)?;
            let explicit = args
                .server
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty());
            let servers = resolve_servers(&self.manager, args.server.as_deref())?;
            let mut output = format!("{EXTERNAL_MCP_CONTENT_NOTICE}\n");
            for server in servers {
                match self
                    .manager
                    .list_resources(&server, context.cancel.clone())
                    .await
                {
                    Ok(resources) => output.push_str(&format_resources(&server, &resources)),
                    Err(error) if explicit => return Err(map_mcp_error(error)),
                    Err(error) => {
                        output.push_str(&format!("MCP 服务器 {server} 资源列表获取失败：{error}\n"))
                    }
                }
            }
            Ok(ToolOutput::success(output))
        })
    }
}

fn format_resources(server: &str, resources: &[McpResourceDescriptor]) -> String {
    if resources.is_empty() {
        return format!("MCP 服务器 {server}：没有可用资源。\n");
    }
    let mut text = format!("MCP 服务器 {server} 资源（{} 个）：\n", resources.len());
    for resource in resources {
        let mime = resource.mime_type.as_deref().unwrap_or("未知");
        let size = resource
            .size
            .map_or_else(|| "未知".to_owned(), |size| size.to_string());
        let description = resource.description.as_deref().unwrap_or("(无描述)");
        text.push_str(&format!(
            "- uri: {}\n  name: {}\n  mime: {mime}\n  size: {size}\n  description: {description}\n",
            resource.uri, resource.name
        ));
    }
    text
}
