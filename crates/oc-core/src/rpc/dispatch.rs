//! JSON-RPC 请求校验与总分发。

use oc_protocol::{
    JSON_RPC_VERSION, JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, methods,
};

use super::response::{rpc_error, store_error_response};
use super::service::CoreService;
use super::state::ConnectionState;
use crate::constants::error_message;

impl CoreService {
    /// 处理一条 JSON-RPC 请求并返回响应。
    pub async fn handle(&self, state: &mut ConnectionState, request: RpcRequest) -> RpcResponse {
        let id = request.id.clone();
        if request.jsonrpc != JSON_RPC_VERSION {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_REQUEST,
                error_message::INVALID_JSON_RPC_VERSION,
            );
        }
        if request.method != methods::INITIALIZE && !state.initialized {
            return rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::NOT_INITIALIZED,
            );
        }
        self.dispatch(state, request).await
    }

    async fn dispatch(&self, state: &mut ConnectionState, request: RpcRequest) -> RpcResponse {
        let RpcRequest {
            id, method, params, ..
        } = request;
        match method.as_str() {
            methods::INITIALIZE => self.handle_initialize(state, id, params).await,
            methods::RUNTIME_HEALTH => self.handle_health(id).await,
            methods::PROJECT_ADD => self.handle_project_add(id, params).await,
            methods::PROJECT_LIST => self.handle_project_list(id).await,
            methods::SESSION_CREATE => self.handle_session_create(id, params).await,
            methods::SESSION_FORK => self.handle_session_fork(id, params).await,
            methods::SESSION_GET => self.handle_session_get(id, params).await,
            methods::SESSION_LIST => self.handle_session_list(id).await,
            methods::SESSION_SUMMARY => self.handle_session_summary(id, params).await,
            methods::SESSION_CONTROLLER_CLAIM => self.handle_controller_claim(id, params).await,
            methods::SESSION_CONTROLLER_RELEASE => self.handle_controller_release(id, params).await,
            methods::SESSION_CONTROLLER_TRANSFER => {
                self.handle_controller_transfer(id, params).await
            }
            methods::EVENT_LIST => self.handle_event_list(id, params).await,
            methods::EVENT_SUBSCRIBE => self.handle_event_subscribe(id, params).await,
            methods::TURN_START => self.handle_turn_start(id, params).await,
            methods::TURN_SUBMIT => self.handle_turn_submit(id, params).await,
            methods::TURN_CANCEL => self.handle_turn_cancel(id, params).await,
            methods::APPROVAL_RESPOND => self.handle_approval_respond(id, params).await,
            methods::APPROVAL_LIST => self.handle_approval_list(id, params).await,
            methods::QUESTION_LIST => self.handle_question_list(id, params).await,
            methods::QUESTION_RESPOND => self.handle_question_respond(id, params).await,
            methods::PERMISSION_EXPLAIN => self.handle_permission_explain(id, params).await,
            methods::SESSION_COMPACT => self.handle_session_compact(id, params).await,
            methods::CONFIG_LIST => self.handle_config_list(id, params).await,
            methods::CONFIG_GET => self.handle_config_get(id, params).await,
            methods::CONFIG_SET => self.handle_config_set(id, params).await,
            methods::CONFIG_UNSET => self.handle_config_unset(id, params).await,
            methods::CONFIG_HISTORY => self.handle_config_history(id, params).await,
            methods::RUNTIME_COST => self.handle_cost(id, params).await,
            methods::MODE_LIST => self.handle_mode_list(id).await,
            methods::AGENT_LIST => self.handle_agent_list(id).await,
            methods::TODO_LIST => self.handle_todo_list(id, params).await,
            methods::GOAL_GET => self.handle_goal_get(id, params).await,
            methods::GOAL_SET => self.handle_goal_set(id, params).await,
            methods::GOAL_PAUSE => self.handle_goal_pause(id, params).await,
            methods::GOAL_RESUME => self.handle_goal_resume(id, params).await,
            methods::GOAL_CLEAR => self.handle_goal_clear(id, params).await,
            methods::MCP_ELICITATION_LIST => self.handle_mcp_elicitation_list(id).await,
            methods::MCP_ELICITATION_RESPOND => {
                self.handle_mcp_elicitation_respond(id, params).await
            }
            methods::PROMPT_LIST => self.handle_prompt_list(id).await,
            methods::PROMPT_PREVIEW => self.handle_prompt_preview(id, params).await,
            methods::MEMORY_LIST => self.handle_memory_list(id, params).await,
            methods::MEMORY_DELETE => self.handle_memory_delete(id, params).await,
            methods::TASK_LIST => self.handle_task_list(id, params).await,
            methods::TASK_DELETE => self.handle_task_delete(id, params).await,
            methods::SKILL_LIST => self.handle_skill_list(id, params).await,
            methods::SKILL_LOAD => self.handle_skill_load(id, params).await,
            methods::CRON_LIST => self.handle_cron_list(id, params).await,
            methods::CRON_DELETE => self.handle_cron_delete(id, params).await,
            methods::CRON_RUN_NOW => self.handle_cron_run_now(id, params).await,
            methods::CRON_PAUSE => self.handle_cron_pause(id, params).await,
            methods::CRON_RESUME => self.handle_cron_resume(id, params).await,
            methods::BACKGROUND_LIST => self.handle_background_list(id, params).await,
            methods::BACKGROUND_OUTPUT => self.handle_background_output(id, params).await,
            methods::BACKGROUND_KILL => self.handle_background_kill(id, params).await,
            methods::MODEL_LIST => self.handle_model_list(id, params).await,
            _ => rpc_error(
                id,
                JsonRpcErrorCode::METHOD_NOT_FOUND,
                error_message::UNKNOWN_METHOD,
            ),
        }
    }

    pub(super) async fn require_controller(
        &self,
        id: RequestId,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<(), Box<RpcResponse>> {
        match self
            .repositories
            .controllers
            .validate_controller(session_id, client_id, lease_epoch)
            .await
        {
            Ok(true) => Ok(()),
            Ok(false) => Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::CONTROLLER_REQUIRED,
            ))),
            Err(error) => Err(Box::new(store_error_response(id, error))),
        }
    }
}
