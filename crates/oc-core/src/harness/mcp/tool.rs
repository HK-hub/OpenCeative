//! MCP 工具适配器：把远端 MCP 工具适配为统一 [`Tool`]。

use std::sync::Arc;

use oc_protocol::ApprovalRisk;
use serde_json::Value;

use crate::harness::tools::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolExposure, ToolFuture, ToolOutput,
};

use super::McpError;
use super::client::{McpClientManager, McpToolDescriptor};

/// 单个远端 MCP 工具的统一适配器。
pub struct McpToolAdapter {
    server: String,
    tool_name: String,
    full_name: String,
    description: String,
    input_schema: Value,
    manager: Arc<dyn McpClientManager>,
}

impl McpToolAdapter {
    /// 创建适配器；`full_name` 为清洗后的全局工具名。
    pub fn new(
        server: String,
        descriptor: McpToolDescriptor,
        full_name: String,
        manager: Arc<dyn McpClientManager>,
    ) -> Self {
        Self {
            server,
            tool_name: descriptor.name,
            full_name,
            description: descriptor.description,
            input_schema: descriptor.input_schema,
            manager,
        }
    }

    /// 所属 MCP 服务器名称。
    pub fn server(&self) -> &str {
        &self.server
    }

    /// 服务器内工具原名。
    pub fn tool_name(&self) -> &str {
        &self.tool_name
    }
}

impl Tool for McpToolAdapter {
    fn name(&self) -> &str {
        &self.full_name
    }

    fn description(&self) -> &str {
        &self.description
    }

    fn parameters_schema(&self) -> Value {
        self.input_schema.clone()
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn exposure(&self) -> ToolExposure {
        ToolExposure::Deferred
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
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
            if *context.cancel.borrow() {
                return Err(ToolError::Cancelled);
            }
            let result = self
                .manager
                .call_tool(
                    &self.server,
                    &self.tool_name,
                    arguments,
                    context.cancel.clone(),
                )
                .await
                .map_err(|error| match error {
                    McpError::Cancelled => ToolError::Cancelled,
                    other => ToolError::Mcp(other.to_string()),
                })?;
            Ok(ToolOutput {
                content: result.content,
                is_error: result.is_error,
                attachments: Vec::new(),
            })
        })
    }
}
