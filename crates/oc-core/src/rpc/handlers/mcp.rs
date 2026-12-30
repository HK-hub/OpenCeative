//! MCP Elicitation 交互 RPC：列出挂起请求与提交用户作答。

use oc_protocol::{
    JsonRpcErrorCode, McpElicitationActionDto, McpElicitationDto, McpElicitationListResult,
    McpElicitationRespondParams, McpElicitationRespondResult, RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::mcp::{McpElicitationAction, McpElicitationResponse};

impl CoreService {
    pub(in crate::rpc) async fn handle_mcp_elicitation_list(&self, id: RequestId) -> RpcResponse {
        let pending = self
            .mcp_elicitation
            .list()
            .into_iter()
            .map(|item| McpElicitationDto {
                id: item.id,
                message: item.message,
                schema: item.schema,
                url: item.url,
                created_at_ms: item.created_at_ms,
                expires_at_ms: item.expires_at_ms,
            })
            .collect();
        rpc_success(id, &McpElicitationListResult { pending })
    }

    pub(in crate::rpc) async fn handle_mcp_elicitation_respond(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: McpElicitationRespondParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let action = match params.action {
            McpElicitationActionDto::Accept => McpElicitationAction::Accept,
            McpElicitationActionDto::Decline => McpElicitationAction::Decline,
            McpElicitationActionDto::Cancel => McpElicitationAction::Cancel,
        };
        let handled = self.mcp_elicitation.respond(
            &params.id,
            McpElicitationResponse {
                action,
                content: params.content,
            },
        );
        if !handled {
            return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND);
        }
        rpc_success(id, &McpElicitationRespondResult { handled: true })
    }
}
