//! Legacy MCP 通知处理：把 rmcp `ClientHandler` 回调转发到统一目录变化 sink。

#![allow(deprecated)]

use std::sync::Arc;

use rmcp::handler::client::ClientHandler;
use rmcp::model::{
    ClientConfig, CreateMessageRequestParams, CreateMessageResult, ElicitRequestParams,
    ElicitResult, ElicitationAction, ErrorData as RmcpError, Role, SamplingContent,
    SamplingMessage, SamplingMessageContentBlock,
};
use rmcp::service::{NotificationContext, RequestContext, RoleClient};

use crate::harness::mcp::{
    McpCatalogChangeSink, McpCatalogKind, McpElicitationAction, McpElicitationRequest,
    McpSamplingMessage, McpSamplingRequest, McpServerRequestHandler,
};

/// 携带目录变化 sink 的 rmcp 客户端 handler。
pub(super) struct CatalogClientHandler {
    config: ClientConfig,
    changes: Arc<dyn McpCatalogChangeSink>,
    enabled: bool,
    server_requests: Arc<dyn McpServerRequestHandler>,
}

impl CatalogClientHandler {
    /// 创建 handler；`enabled=false` 时忽略通知（不失效缓存/不触发刷新）。
    pub(super) fn new(
        config: ClientConfig,
        changes: Arc<dyn McpCatalogChangeSink>,
        enabled: bool,
        server_requests: Arc<dyn McpServerRequestHandler>,
    ) -> Self {
        Self {
            config,
            changes,
            enabled,
            server_requests,
        }
    }

    fn notify(&self, kind: McpCatalogKind) {
        if self.enabled {
            self.changes.catalog_changed(kind);
        }
    }
}

impl ClientHandler for CatalogClientHandler {
    fn get_info(&self) -> ClientConfig {
        self.config.clone()
    }

    async fn on_tool_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Tools);
    }

    async fn on_resource_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Resources);
    }

    async fn on_prompt_list_changed(&self, _context: NotificationContext<RoleClient>) {
        self.notify(McpCatalogKind::Prompts);
    }

    #[allow(deprecated)]
    async fn create_message(
        &self,
        params: CreateMessageRequestParams,
        _context: RequestContext<RoleClient>,
    ) -> Result<CreateMessageResult, RmcpError> {
        let messages = params
            .messages
            .iter()
            .map(sampling_message)
            .collect::<Vec<_>>();
        let request = McpSamplingRequest {
            system_prompt: params.system_prompt,
            messages,
            max_tokens: params.max_tokens,
        };
        let response = self
            .server_requests
            .sample(request)
            .await
            .map_err(|reason| RmcpError::internal_error(reason, None))?;
        let message = SamplingMessage::assistant_text(response.text);
        Ok(CreateMessageResult::new(message, response.model))
    }

    async fn create_elicitation(
        &self,
        request: ElicitRequestParams,
        _context: RequestContext<RoleClient>,
    ) -> Result<ElicitResult, RmcpError> {
        let request = match request {
            ElicitRequestParams::FormElicitationParams {
                message,
                requested_schema,
                ..
            } => McpElicitationRequest {
                message,
                schema: serde_json::to_value(requested_schema).ok(),
                url: None,
            },
            ElicitRequestParams::UrlElicitationParams { message, url, .. } => {
                McpElicitationRequest {
                    message,
                    schema: None,
                    url: Some(url),
                }
            }
            _ => {
                return Ok(ElicitResult::new(ElicitationAction::Decline));
            }
        };
        let response = self
            .server_requests
            .elicit(request)
            .await
            .map_err(|reason| RmcpError::internal_error(reason, None))?;
        let action = match response.action {
            McpElicitationAction::Accept => ElicitationAction::Accept,
            McpElicitationAction::Decline => ElicitationAction::Decline,
            McpElicitationAction::Cancel => ElicitationAction::Cancel,
        };
        let mut result = ElicitResult::new(action);
        if let Some(content) = response.content {
            result = result.with_content(content);
        }
        Ok(result)
    }
}

#[allow(deprecated)]
fn sampling_message(message: &SamplingMessage) -> McpSamplingMessage {
    let role = match message.role {
        Role::Assistant => "assistant",
        _ => "user",
    };
    let blocks = match &message.content {
        SamplingContent::Single(block) => vec![sampling_block(block)],
        SamplingContent::Multiple(blocks) => blocks.iter().map(sampling_block).collect(),
    };
    McpSamplingMessage {
        role: role.to_owned(),
        content: blocks.join("\n"),
    }
}

#[allow(deprecated)]
fn sampling_block(block: &SamplingMessageContentBlock) -> String {
    match block {
        SamplingMessageContentBlock::Text(text) => text.text.clone(),
        SamplingMessageContentBlock::Image(_) => "[image]".to_owned(),
        SamplingMessageContentBlock::Audio(_) => "[audio]".to_owned(),
        SamplingMessageContentBlock::ToolUse(tool) => {
            format!("[tool_use:{} {:?}]", tool.name, tool.input)
        }
        SamplingMessageContentBlock::ToolResult(result) => {
            format!("[tool_result:{}]", result.tool_use_id)
        }
        _ => "[unsupported content]".to_owned(),
    }
}
