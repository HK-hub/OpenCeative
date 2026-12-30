//! 会话目标（Goal）RPC：读取、设置、暂停、恢复与清除。

use oc_protocol::{
    GoalControlParams, GoalGetParams, GoalResult, GoalSetParams, JsonRpcErrorCode, RequestId,
    RpcResponse, Session, SessionGoal,
};
use serde_json::Value;

use crate::constants::error_message;
use crate::harness::goal::{GoalError, GoalSetRequest, REASON_USER_PAUSED};

use super::super::response::{
    harness_error_response, parse_params, rpc_error, rpc_success, store_error_response,
};
use super::super::service::CoreService;

const SUBAGENT_GOAL_DENIED: &str = "子代理会话不支持目标管理";
const GOAL_DISABLED: &str = "会话目标子系统已禁用";

impl CoreService {
    pub(in crate::rpc) async fn handle_goal_get(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: GoalGetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = load_session(self, &id, &params.session_id).await {
            return *response;
        }
        match self
            .harness
            .loop_runtime
            .goal_manager
            .get(&params.session_id)
            .await
        {
            Ok(goal) => rpc_success(
                id,
                &GoalResult {
                    goal,
                    changed: false,
                },
            ),
            Err(error) => goal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_goal_set(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: GoalSetParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let session = match load_session(self, &id, &params.session_id).await {
            Ok(session) => session,
            Err(response) => return *response,
        };
        if !is_top_level(&session) {
            return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, SUBAGENT_GOAL_DENIED);
        }
        let goal_settings = match self.resolve_goal_settings(id.clone(), &session).await {
            Ok(settings) => settings,
            Err(response) => return *response,
        };
        let request = GoalSetRequest {
            session_id: params.session_id,
            objective: params.objective,
            max_turns: params.max_turns,
            token_budget: params.token_budget,
            request_budget: params.request_budget,
            active_time_budget_ms: params.active_time_budget_ms,
            settings: goal_settings,
        };
        match self
            .harness
            .loop_runtime
            .goal_manager
            .set_user_goal(request)
            .await
        {
            Ok(goal) => rpc_success(
                id,
                &GoalResult {
                    goal: Some(goal),
                    changed: true,
                },
            ),
            Err(error) => goal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_goal_pause(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let (id, session, params) = match self.prepare_goal_control(id, params).await {
            Ok(parts) => parts,
            Err(response) => return *response,
        };
        match self
            .harness
            .loop_runtime
            .goal_manager
            .pause(&params.session_id, REASON_USER_PAUSED)
            .await
        {
            Ok(Some(goal)) => rpc_success(
                id,
                &GoalResult {
                    goal: Some(goal),
                    changed: true,
                },
            ),
            Ok(None) => match current_goal(self, &session.id).await {
                Ok(goal) => rpc_success(
                    id,
                    &GoalResult {
                        goal,
                        changed: false,
                    },
                ),
                Err(error) => goal_error_response(id, error),
            },
            Err(error) => goal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_goal_resume(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let (id, session, params) = match self.prepare_goal_control(id, params).await {
            Ok(parts) => parts,
            Err(response) => return *response,
        };
        match self
            .harness
            .loop_runtime
            .goal_manager
            .resume(&params.session_id)
            .await
        {
            Ok(Some(goal)) => rpc_success(
                id,
                &GoalResult {
                    goal: Some(goal),
                    changed: true,
                },
            ),
            Ok(None) => match current_goal(self, &session.id).await {
                Ok(goal) => rpc_success(
                    id,
                    &GoalResult {
                        goal,
                        changed: false,
                    },
                ),
                Err(error) => goal_error_response(id, error),
            },
            Err(error) => goal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_goal_clear(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let (id, _session, params) = match self.prepare_goal_control(id, params).await {
            Ok(parts) => parts,
            Err(response) => return *response,
        };
        match self
            .harness
            .loop_runtime
            .goal_manager
            .clear(&params.session_id)
            .await
        {
            Ok(changed) => rpc_success(
                id,
                &GoalResult {
                    goal: None,
                    changed,
                },
            ),
            Err(error) => goal_error_response(id, error),
        }
    }

    async fn prepare_goal_control(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> Result<(RequestId, Session, GoalControlParams), Box<RpcResponse>> {
        let params: GoalControlParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return Err(response),
        };
        self.require_controller(
            id.clone(),
            &params.session_id,
            &params.client_id,
            params.lease_epoch,
        )
        .await?;
        let session = load_session(self, &id, &params.session_id).await?;
        if !is_top_level(&session) {
            return Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                SUBAGENT_GOAL_DENIED,
            )));
        }
        let goal_settings = self.resolve_goal_settings(id.clone(), &session).await?;
        if !goal_settings.enabled {
            return Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                GOAL_DISABLED,
            )));
        }
        Ok((id, session, params))
    }

    async fn resolve_goal_settings(
        &self,
        id: RequestId,
        session: &Session,
    ) -> Result<crate::harness::goal::GoalSettings, Box<RpcResponse>> {
        match self
            .harness
            .loop_runtime
            .scope_resolver
            .resolve(session, self.harness.current_settings())
            .await
        {
            Ok(resolved) => Ok(resolved.settings.goal),
            Err(error) => Err(Box::new(harness_error_response(id, error))),
        }
    }
}

async fn load_session(
    service: &CoreService,
    id: &RequestId,
    session_id: &str,
) -> Result<Session, Box<RpcResponse>> {
    match service.repositories.sessions.get_session(session_id).await {
        Ok(Some(session)) => Ok(session),
        Ok(None) => Err(Box::new(rpc_error(
            id.clone(),
            JsonRpcErrorCode::NOT_FOUND,
            error_message::NOT_FOUND,
        ))),
        Err(error) => Err(Box::new(store_error_response(id.clone(), error))),
    }
}

fn is_top_level(session: &Session) -> bool {
    session.parent_session_id.is_none() && session.delegation_depth == 0
}

async fn current_goal(
    service: &CoreService,
    session_id: &str,
) -> Result<Option<SessionGoal>, GoalError> {
    service
        .harness
        .loop_runtime
        .goal_manager
        .get(session_id)
        .await
}

fn goal_error_response(id: RequestId, error: GoalError) -> RpcResponse {
    match error {
        GoalError::Store(error) => store_error_response(id, error),
        GoalError::NotFound => rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND),
        GoalError::Conflict(message) => rpc_error(
            id,
            JsonRpcErrorCode::CONFLICT,
            format!("目标并发冲突：{message}"),
        ),
        other => rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, other.to_string()),
    }
}
