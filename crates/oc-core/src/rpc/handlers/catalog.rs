//! 模式、Agent Profile 与会话待办查询 RPC。

use oc_protocol::{
    AgentListResult, JsonRpcErrorCode, ModeListResult, RequestId, RpcResponse, SessionIdParams,
    TodoListResult,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;

impl CoreService {
    pub(in crate::rpc) async fn handle_mode_list(&self, id: RequestId) -> RpcResponse {
        rpc_success(
            id,
            &ModeListResult {
                modes: self.harness.modes.packs(),
            },
        )
    }

    pub(in crate::rpc) async fn handle_agent_list(&self, id: RequestId) -> RpcResponse {
        rpc_success(
            id,
            &AgentListResult {
                agents: self.harness.agents.descriptors(),
            },
        )
    }

    pub(in crate::rpc) async fn handle_todo_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND);
            }
            Err(error) => return store_error_response(id, error),
        }
        match self.repositories.todos.list(&params.session_id).await {
            Ok(items) => rpc_success(id, &TodoListResult { items }),
            Err(error) => store_error_response(id, error),
        }
    }
}
