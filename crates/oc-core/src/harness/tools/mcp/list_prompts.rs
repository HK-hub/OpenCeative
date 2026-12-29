//! `list_mcp_prompts` 工具：列出 MCP 提示词模板。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{EXTERNAL_MCP_CONTENT_NOTICE, check_cancelled, parse_arguments};
use super::common::{map_mcp_error, resolve_servers};
use crate::harness::mcp::{McpClientManager, McpPromptDescriptor};

#[derive(Debug, Clone, Deserialize)]
struct ListPromptsArgs {
    #[serde(default)]
    server: Option<String>,
}

/// 列出 MCP 提示词模板的只读工具。
pub struct ListMcpPromptsTool {
    manager: Arc<dyn McpClientManager>,
}

impl ListMcpPromptsTool {
    /// 使用 MCP 管理器端口创建工具。
    pub fn new(manager: &Arc<dyn McpClientManager>) -> Self {
        Self {
            manager: Arc::clone(manager),
        }
    }
}

impl Tool for ListMcpPromptsTool {
    fn name(&self) -> &str {
        tool_names::LIST_MCP_PROMPTS
    }

    fn description(&self) -> &str {
        "列出 MCP 服务器提供的提示词模板及参数。server 可选；省略时列出全部已配置服务器，单个服务器失败不会影响其他服务器。"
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
            let args: ListPromptsArgs = parse_arguments(arguments)?;
            let explicit = args
                .server
                .as_deref()
                .is_some_and(|value| !value.trim().is_empty());
            let servers = resolve_servers(&self.manager, args.server.as_deref())?;
            let mut output = format!("{EXTERNAL_MCP_CONTENT_NOTICE}\n");
            for server in servers {
                match self
                    .manager
                    .list_prompts(&server, context.cancel.clone())
                    .await
                {
                    Ok(prompts) => output.push_str(&format_prompts(&server, &prompts)),
                    Err(error) if explicit => return Err(map_mcp_error(error)),
                    Err(error) => output.push_str(&format!(
                        "MCP 服务器 {server} 提示词列表获取失败：{error}\n"
                    )),
                }
            }
            Ok(ToolOutput::success(output))
        })
    }
}

fn format_prompts(server: &str, prompts: &[McpPromptDescriptor]) -> String {
    if prompts.is_empty() {
        return format!("MCP 服务器 {server}：没有可用提示词。\n");
    }
    let mut text = format!("MCP 服务器 {server} 提示词（{} 个）：\n", prompts.len());
    for prompt in prompts {
        let description = prompt.description.as_deref().unwrap_or("(无描述)");
        text.push_str(&format!(
            "- name: {}\n  description: {description}\n",
            prompt.name
        ));
        for argument in &prompt.arguments {
            let required = if argument.required {
                "必填"
            } else {
                "可选"
            };
            let detail = argument.description.as_deref().unwrap_or("(无描述)");
            text.push_str(&format!(
                "  argument: {}（{required}）{detail}\n",
                argument.name
            ));
        }
    }
    text
}
