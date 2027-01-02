//! JSON-RPC 请求校验与按命名空间分发。

use oc_protocol::{
    JSON_RPC_VERSION, JsonRpcErrorCode, RequestId, RpcRequest, RpcResponse, methods,
};
use serde_json::Value;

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
        if request.method == methods::INITIALIZE {
            let RpcRequest { id, params, .. } = request;
            return self.handle_initialize(state, id, params).await;
        }
        if !state.initialized {
            return rpc_error(
                id,
                JsonRpcErrorCode::UNAUTHORIZED,
                error_message::NOT_INITIALIZED,
            );
        }
        self.dispatch(request).await
    }

    async fn dispatch(&self, request: RpcRequest) -> RpcResponse {
        let RpcRequest {
            id, method, params, ..
        } = request;
        match namespace(&method) {
            ns if ns == namespace(methods::RUNTIME_HEALTH)
                || ns == namespace(methods::RUNTIME_COST)
                || ns == namespace(methods::PROJECT_ADD) =>
            {
                self.dispatch_runtime_project(id, &method, params).await
            }
            ns if ns == namespace(methods::SESSION_CREATE) => {
                self.dispatch_session(id, &method, params).await
            }
            ns if ns == namespace(methods::EVENT_LIST) => {
                self.dispatch_event(id, &method, params).await
            }
            ns if ns == namespace(methods::TURN_START) => {
                self.dispatch_turn(id, &method, params).await
            }
            ns if ns == namespace(methods::APPROVAL_RESPOND)
                || ns == namespace(methods::QUESTION_LIST)
                || ns == namespace(methods::PERMISSION_EXPLAIN) =>
            {
                self.dispatch_interaction(id, &method, params).await
            }
            ns if ns == namespace(methods::CONFIG_LIST) => {
                self.dispatch_config(id, &method, params).await
            }
            ns if ns == namespace(methods::MODE_LIST)
                || ns == namespace(methods::AGENT_LIST)
                || ns == namespace(methods::TODO_LIST)
                || ns == namespace(methods::GOAL_GET)
                || ns == namespace(methods::MCP_ELICITATION_LIST) =>
            {
                self.dispatch_workspace(id, &method, params).await
            }
            ns if ns == namespace(methods::PROMPT_LIST)
                || ns == namespace(methods::MEMORY_LIST)
                || ns == namespace(methods::TASK_LIST)
                || ns == namespace(methods::SKILL_LIST)
                || ns == namespace(methods::CRON_LIST)
                || ns == namespace(methods::BACKGROUND_LIST)
                || ns == namespace(methods::MODEL_LIST) =>
            {
                self.dispatch_catalog(id, &method, params).await
            }
            ns if ns == namespace(methods::TERMINAL_LIST) => {
                self.dispatch_terminal(id, &method, params).await
            }
            ns if ns == namespace(methods::EVENT_TRIGGER_LIST) => {
                self.dispatch_event_trigger(id, &method, params).await
            }
            ns if ns == namespace(methods::WORKSPACE_SEARCH_FILES)
                || ns == namespace(methods::WORKTREE_LIST) =>
            {
                self.dispatch_workspace_search(id, &method, params).await
            }
            _ => method_not_found(id),
        }
    }

    async fn dispatch_runtime_project(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::RUNTIME_HEALTH => self.handle_health(id).await,
            methods::RUNTIME_COST => self.handle_cost(id, params).await,
            methods::PROJECT_ADD => self.handle_project_add(id, params).await,
            methods::PROJECT_LIST => self.handle_project_list(id).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_session(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::SESSION_CREATE => self.handle_session_create(id, params).await,
            methods::SESSION_FORK => self.handle_session_fork(id, params).await,
            methods::SESSION_UPDATE => self.handle_session_update(id, params).await,
            methods::SESSION_ARCHIVE => self.handle_session_archive(id, params).await,
            methods::SESSION_DELETE => self.handle_session_delete(id, params).await,
            methods::SESSION_MESSAGES => self.handle_session_messages(id, params).await,
            methods::SESSION_GET => self.handle_session_get(id, params).await,
            methods::SESSION_LIST => self.handle_session_list(id).await,
            methods::SESSION_SUMMARY => self.handle_session_summary(id, params).await,
            methods::SESSION_CONTROLLER_CLAIM => self.handle_controller_claim(id, params).await,
            methods::SESSION_CONTROLLER_RELEASE => self.handle_controller_release(id, params).await,
            methods::SESSION_CONTROLLER_TRANSFER => {
                self.handle_controller_transfer(id, params).await
            }
            methods::SESSION_COMPACT => self.handle_session_compact(id, params).await,
            methods::SESSION_SHELL => self.handle_session_shell(id, params).await,
            methods::SESSION_SHELL_CANCEL => self.handle_session_shell_cancel(id, params).await,
            methods::SESSION_BTW => self.handle_session_btw(id, params).await,
            methods::SESSION_INBOX_ENQUEUE => self.handle_inbox_enqueue(id, params).await,
            methods::SESSION_INBOX_LIST => self.handle_inbox_list(id, params).await,
            methods::SESSION_INBOX_EDIT => self.handle_inbox_edit(id, params).await,
            methods::SESSION_INBOX_CANCEL => self.handle_inbox_cancel(id, params).await,
            methods::SESSION_INBOX_STEER => self.handle_inbox_steer(id, params).await,
            methods::SESSION_INBOX_REORDER => self.handle_inbox_reorder(id, params).await,
            methods::SESSION_INBOX_SEND_NOW => self.handle_inbox_send_now(id, params).await,
            methods::SESSION_INBOX_RESUME => self.handle_inbox_resume(id, params).await,
            methods::SESSION_CHECKPOINT_CREATE => self.handle_checkpoint_create(id, params).await,
            methods::SESSION_CHECKPOINT_LIST => self.handle_checkpoint_list(id, params).await,
            methods::SESSION_CHECKPOINT_PREVIEW => self.handle_checkpoint_preview(id, params).await,
            methods::SESSION_CHECKPOINT_RESTORE => self.handle_checkpoint_restore(id, params).await,
            methods::SESSION_CHECKPOINT_DELETE => self.handle_checkpoint_delete(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_event(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::EVENT_LIST => self.handle_event_list(id, params).await,
            methods::EVENT_SUBSCRIBE => self.handle_event_subscribe(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_turn(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::TURN_START => self.handle_turn_start(id, params).await,
            methods::TURN_SUBMIT => self.handle_turn_submit(id, params).await,
            methods::TURN_CANCEL => self.handle_turn_cancel(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_interaction(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::APPROVAL_RESPOND => self.handle_approval_respond(id, params).await,
            methods::APPROVAL_LIST => self.handle_approval_list(id, params).await,
            methods::QUESTION_LIST => self.handle_question_list(id, params).await,
            methods::QUESTION_RESPOND => self.handle_question_respond(id, params).await,
            methods::PERMISSION_EXPLAIN => self.handle_permission_explain(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_config(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::CONFIG_LIST => self.handle_config_list(id, params).await,
            methods::CONFIG_GET => self.handle_config_get(id, params).await,
            methods::CONFIG_SET => self.handle_config_set(id, params).await,
            methods::CONFIG_UNSET => self.handle_config_unset(id, params).await,
            methods::CONFIG_HISTORY => self.handle_config_history(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_workspace(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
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
            _ => method_not_found(id),
        }
    }

    async fn dispatch_catalog(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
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
            methods::CRON_UPDATE => self.handle_cron_update(id, params).await,
            methods::BACKGROUND_LIST => self.handle_background_list(id, params).await,
            methods::BACKGROUND_OUTPUT => self.handle_background_output(id, params).await,
            methods::BACKGROUND_KILL => self.handle_background_kill(id, params).await,
            methods::MODEL_LIST => self.handle_model_list(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_terminal(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::TERMINAL_LIST => self.handle_terminal_list(id, params).await,
            methods::TERMINAL_SPAWN => self.handle_terminal_spawn(id, params).await,
            methods::TERMINAL_WRITE => self.handle_terminal_write(id, params).await,
            methods::TERMINAL_READ => self.handle_terminal_read(id, params).await,
            methods::TERMINAL_RESIZE => self.handle_terminal_resize(id, params).await,
            methods::TERMINAL_KILL => self.handle_terminal_kill(id, params).await,
            methods::TERMINAL_REMOVE => self.handle_terminal_remove(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_event_trigger(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::EVENT_TRIGGER_LIST => self.handle_event_trigger_list(id, params).await,
            methods::EVENT_TRIGGER_CREATE => self.handle_event_trigger_create(id, params).await,
            methods::EVENT_TRIGGER_DELETE => self.handle_event_trigger_delete(id, params).await,
            _ => method_not_found(id),
        }
    }

    async fn dispatch_workspace_search(
        &self,
        id: RequestId,
        method: &str,
        params: Option<Value>,
    ) -> RpcResponse {
        match method {
            methods::WORKSPACE_SEARCH_FILES => self.handle_workspace_search_files(id, params).await,
            methods::WORKSPACE_GIT_DIFF => self.handle_workspace_git_diff(id, params).await,
            methods::TEAM_ROSTER => self.handle_team_roster(id, params).await,
            methods::WORKTREE_LIST => self.handle_worktree_list(id, params).await,
            _ => method_not_found(id),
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

fn namespace(method: &str) -> &str {
    method.split('.').next().unwrap_or_default()
}

fn method_not_found(id: RequestId) -> RpcResponse {
    rpc_error(
        id,
        JsonRpcErrorCode::METHOD_NOT_FOUND,
        error_message::UNKNOWN_METHOD,
    )
}
