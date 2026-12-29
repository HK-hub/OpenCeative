//! `list_mcp_resource_templates` 工具：列出 MCP 资源 URI 模板。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_MCP_CONTENT_NOTICE, check_cancelled, parse_arguments};
use super::common::{map_mcp_error, resolve_servers};
use crate::harness::mcp::{McpClientManager, McpResourceTemplateDescriptor};

#[derive(Debug, Clone, Deserialize)]
struct ListTemplatesArgs {
    #[serde(default)]
    server: Option<String>,
}

/// 列出 MCP 资源模板的只读工具。
pub struct ListMcpResourceTemplatesTool {
    manager: Arc<dyn McpClientManager>,
}

impl ListMcpResourceTemplatesTool {
    /// 使用 MCP 管理器端口创建工具。
    pub fn new(manager: &Arc<dyn McpClientManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for ListMcpResourceTemplatesTool {
    fn name(&self) -> &str {
        tool_names::LIST_MCP_RESOURCE_TEMPLATES
    }

    fn description(&self) -> &str {
        "列出 MCP 服务器提供的资源 URI 模板（RFC 6570），用于构造动态资源 URI；server 可选，省略时列出全部已配置服务器。"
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
            let args: ListTemplatesArgs = parse_arguments(arguments)?;
            let explicit = args
                .server
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty());
            let servers = resolve_servers(&self.manager, args.server.as_deref())?;
            let mut output = format!("{EXTERNAL_MCP_CONTENT_NOTICE}\n");
            for server in servers {
                match self
                    .manager
                    .list_resource_templates(&server, context.cancel.clone())
                    .await
                {
                    Ok(templates) => output.push_str(&format_templates(&server, &templates)),
                    Err(error) if explicit => return Err(map_mcp_error(error)),
                    Err(error) => {
                        output.push_str(&format!("MCP 服务器 {server} 资源模板获取失败：{error}\n"))
                    }
                }
            }
            Ok(ToolOutput::success(output))
        })
    }
}

fn format_templates(server: &str, templates: &[McpResourceTemplateDescriptor]) -> String {
    if templates.is_empty() {
        return format!("MCP 服务器 {server}：没有可用资源模板。\n");
    }
    let mut text = format!("MCP 服务器 {server} 资源模板（{} 个）：\n", templates.len());
    for template in templates {
        let mime = template.mime_type.as_deref().unwrap_or("未知");
        let description = template.description.as_deref().unwrap_or("(无描述)");
        text.push_str(&format!(
            "- uri_template: {}\n  name: {}\n  mime: {mime}\n  description: {description}\n",
            template.uri_template, template.name
        ));
    }
    text
}
