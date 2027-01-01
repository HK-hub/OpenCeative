//! 会话创建、查询、分叉与摘要 RPC 处理器。

use oc_protocol::{
    CreateSessionParams, RequestId, RpcResponse, SessionCreateResult, SessionForkParams,
    SessionIdParams, SessionListResult, SessionMessagesResult, SessionSummaryResult,
    SessionUpdateParams, SessionUpdateResult, modes,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::domain::repositories::SessionUpdate;

const MAX_SESSION_TITLE_CHARS: usize = 200;

impl CoreService {
    pub(in crate::rpc) async fn handle_session_create(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let mut params: CreateSessionParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let mode = params
            .mode
            .clone()
            .unwrap_or_else(|| modes::DEFAULT.to_owned());
        if !modes::is_valid(&mode) || self.harness.modes.get(&mode).is_none() {
            return super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::INVALID_PARAMS,
                format!(
                    "{}：{mode}",
                    crate::constants::error_message::UNSUPPORTED_MODE
                ),
            );
        }
        if let Some(profile) = params.agent_profile.as_deref()
            && self.harness.agents.profile(profile).is_none()
        {
            return super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::INVALID_PARAMS,
                format!(
                    "{}：{profile}",
                    crate::constants::error_message::UNSUPPORTED_AGENT_PROFILE
                ),
            );
        }
        params.mode = Some(mode);
        match self.repositories.sessions.create_session(params).await {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_get(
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
            Ok(Some(session)) => rpc_success(id, &session),
            Ok(None) => super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_fork(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionForkParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.source_session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        match self.fork.fork(params).await {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(error) => fork_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.sessions.list_sessions().await {
            Ok(sessions) => rpc_success(id, &SessionListResult { sessions }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_update(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        use oc_protocol::JsonRpcErrorCode;

        let params: SessionUpdateParams = match parse_params(id.clone(), params) {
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
        if params.agent_profile.is_some() && params.clear_agent_profile {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "agent_profile 与 clear_agent_profile 不能同时提供",
            );
        }
        let title = match params.title {
            Some(raw) => match validate_session_title(&raw) {
                Ok(title) => Some(title),
                Err(message) => return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, message),
            },
            None => None,
        };
        let mode = match params.mode {
            Some(raw) => {
                let normalized = raw.trim().to_owned();
                if !modes::is_valid(&normalized) || self.harness.modes.get(&normalized).is_none() {
                    return rpc_error(
                        id,
                        JsonRpcErrorCode::INVALID_PARAMS,
                        format!(
                            "{}：{normalized}",
                            crate::constants::error_message::UNSUPPORTED_MODE
                        ),
                    );
                }
                Some(normalized)
            }
            None => None,
        };
        let agent_profile = match params.agent_profile {
            Some(raw) => {
                let profile = raw.trim().to_owned();
                if profile.is_empty() || self.harness.agents.profile(&profile).is_none() {
                    return rpc_error(
                        id,
                        JsonRpcErrorCode::INVALID_PARAMS,
                        format!(
                            "{}：{profile}",
                            crate::constants::error_message::UNSUPPORTED_AGENT_PROFILE
                        ),
                    );
                }
                Some(profile)
            }
            None => None,
        };
        let update = SessionUpdate {
            title,
            mode,
            agent_profile,
            clear_agent_profile: params.clear_agent_profile,
        };
        if update.is_empty() {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "session.update 至少需要一个更新字段",
            );
        }
        match self
            .repositories
            .sessions
            .update_session(&params.session_id, update)
            .await
        {
            Ok(session) => rpc_success(id, &SessionUpdateResult { session }),
            Err(error @ crate::domain::error::StoreError::SessionNotFound(_)) => {
                store_error_response(id, error)
            }
            Err(error @ crate::domain::error::StoreError::InvalidData(_)) => {
                rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
            }
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_messages(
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
                return super::super::response::rpc_error(
                    id,
                    oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                    crate::constants::error_message::NOT_FOUND,
                );
            }
            Err(error) => return store_error_response(id, error),
        }
        match self
            .repositories
            .messages
            .list_messages(&params.session_id)
            .await
        {
            Ok(messages) => rpc_success(id, &SessionMessagesResult { messages }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_summary(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.session_summary(&params.session_id).await {
            Ok(Some(summary)) => rpc_success(id, &SessionSummaryResult { summary }),
            Ok(None) => super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
            Err(error) => store_error_response(id, error),
        }
    }
}

fn validate_session_title(raw: &str) -> Result<String, String> {
    let title = raw.trim();
    if title.is_empty() {
        return Err("会话标题不能为空".to_owned());
    }
    if title.chars().count() > MAX_SESSION_TITLE_CHARS {
        return Err(format!("会话标题不能超过 {MAX_SESSION_TITLE_CHARS} 个字符"));
    }
    if title.chars().any(char::is_control) {
        return Err("会话标题不能包含控制字符".to_owned());
    }
    Ok(title.to_owned())
}

fn fork_error_response(
    id: RequestId,
    error: crate::harness::session_fork::ForkError,
) -> RpcResponse {
    use crate::harness::session_fork::ForkError;
    match error {
        ForkError::SourceNotFound(_)
        | ForkError::InvalidSource(_)
        | ForkError::InvalidBoundary(_)
        | ForkError::InvalidOverride(_) => rpc_error(
            id,
            oc_protocol::JsonRpcErrorCode::INVALID_PARAMS,
            error.to_string(),
        ),
        ForkError::Conflict(_) => rpc_error(
            id,
            oc_protocol::JsonRpcErrorCode::CONFLICT,
            error.to_string(),
        ),
        ForkError::WorkspaceProvisionFailed(_) | ForkError::Config(_) | ForkError::Store(_) => {
            rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::INTERNAL_ERROR,
                crate::constants::error_message::INTERNAL_ERROR,
            )
        }
    }
}
