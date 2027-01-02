//! 会话列表、归档、删除与元数据更新 RPC 处理器。

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, SessionListResult, SessionUpdateParams,
    SessionUpdateResult, modes,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use super::session::validate_session_title;
use crate::domain::repositories::SessionUpdate;
impl CoreService {
    pub(in crate::rpc) async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        let sessions = self.repositories.sessions.list_sessions().await;
        let archived = self.repositories.sessions.archived_session_ids().await;
        match (sessions, archived) {
            (Ok(sessions), Ok(archived_session_ids)) => rpc_success(
                id,
                &SessionListResult {
                    sessions,
                    archived_session_ids,
                },
            ),
            (Err(error), _) | (_, Err(error)) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_archive(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        use oc_protocol::{SessionArchiveParams, SessionArchiveResult};

        let params: SessionArchiveParams = match parse_params(id.clone(), params) {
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
        match self
            .repositories
            .sessions
            .archive_session(&params.session_id, params.archived)
            .await
        {
            Ok(session) => rpc_success(
                id,
                &SessionArchiveResult {
                    session,
                    archived: params.archived,
                },
            ),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        use oc_protocol::{SessionDeleteParams, SessionDeleteResult};

        let params: SessionDeleteParams = match parse_params(id.clone(), params) {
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
        match self
            .repositories
            .sessions
            .delete_session(&params.session_id)
            .await
        {
            Ok(()) => rpc_success(
                id,
                &SessionDeleteResult {
                    session_id: params.session_id,
                    deleted: true,
                },
            ),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_update(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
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
            Some(raw) => match validate_session_title(raw.trim()) {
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
        let cwd = match params.cwd {
            Some(raw) => match super::session_workspace::canonicalize_session_cwd(raw).await {
                Ok(cwd) => Some(cwd),
                Err(message) => {
                    return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, message);
                }
            },
            None => None,
        };
        let additional_dirs = match params.additional_dirs {
            Some(raw) => {
                let validation_cwd = match cwd.as_deref() {
                    Some(cwd) => cwd.to_owned(),
                    None => match self
                        .repositories
                        .sessions
                        .get_session(&params.session_id)
                        .await
                    {
                        Ok(Some(session)) => session.cwd,
                        Ok(None) => {
                            return rpc_error(
                                id,
                                JsonRpcErrorCode::NOT_FOUND,
                                crate::constants::error_message::NOT_FOUND,
                            );
                        }
                        Err(error) => return store_error_response(id, error),
                    },
                };
                match super::session_workspace::normalize_session_additional_dirs(
                    &validation_cwd,
                    raw,
                )
                .await
                {
                    Ok(dirs) => Some(dirs),
                    Err(message) => {
                        return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, message);
                    }
                }
            }
            None => None,
        };
        let update = SessionUpdate {
            title,
            mode,
            agent_profile,
            clear_agent_profile: params.clear_agent_profile,
            cwd,
            additional_dirs,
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
}
