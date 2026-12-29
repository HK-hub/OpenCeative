//! `read_mcp_resource` 工具：按 URI 读取 MCP 资源内容。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_MCP_CONTENT_NOTICE, check_cancelled, parse_arguments};
use super::common::{map_mcp_error, resolve_servers};
use crate::harness::mcp::{McpClientManager, McpResourceContent};

#[derive(Debug, Clone, Deserialize)]
struct ReadResourceArgs {
    server: String,
    uri: String,
}

/// 读取 MCP 资源内容的工具（外部内容默认进入审批）。
pub struct ReadMcpResourceTool {
    manager: Arc<dyn McpClientManager>,
}

impl ReadMcpResourceTool {
    /// 使用 MCP 管理器端口创建工具。
    pub fn new(manager: &Arc<dyn McpClientManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for ReadMcpResourceTool {
    fn name(&self) -> &str {
        tool_names::READ_MCP_RESOURCE
    }

    fn description(&self) -> &str {
        "按 URI 读取 MCP 服务器上的单个资源。文本内容超过上限时会截断并标注；二进制内容仅返回元数据不内联 base64。返回内容属于不可信外部数据。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "server": {"type": "string", "minLength": 1, "description": "MCP 服务器名称"},
                "uri": {"type": "string", "minLength": 1, "description": "资源 URI"}
            },
            "required": ["server", "uri"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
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
            let args: ReadResourceArgs = parse_arguments(arguments)?;
            let server = args.server.trim();
            let uri = args.uri.trim();
            if server.is_empty() || uri.is_empty() {
                return Err(ToolError::InvalidArguments(
                    "server 与 uri 不能为空".to_owned(),
                ));
            }
            let _ = resolve_servers(&self.manager, Some(server))?;
            let result = self
                .manager
                .read_resource(server, uri.to_owned(), context.cancel.clone())
                .await
                .map_err(map_mcp_error)?;
            let mut output = format!("{EXTERNAL_MCP_CONTENT_NOTICE}\n");
            if result.contents.is_empty() {
                output.push_str(&format!("资源 {uri} 没有返回内容。\n"));
            }
            for content in result.contents {
                output.push_str(&format_content(&content));
            }
            Ok(ToolOutput::success(output))
        })
    }
}

fn format_content(content: &McpResourceContent) -> String {
    match content {
        McpResourceContent::Text {
            uri,
            mime_type,
            text,
            truncated,
            original_bytes,
        } => {
            let mime = mime_type.as_deref().unwrap_or("未知");
            let suffix = if *truncated {
                format!("，已截断，原始 {original_bytes} 字节")
            } else {
                format!("{original_bytes} 字节")
            };
            format!("资源 {uri}（mime={mime}，{suffix}）：\n{text}\n")
        }
        McpResourceContent::Blob {
            uri,
            mime_type,
            size_bytes,
        } => {
            let mime = mime_type.as_deref().unwrap_or("未知");
            format!("资源 {uri}（mime={mime}）：二进制内容 {size_bytes} 字节，未内联。\n")
        }
    }
}
