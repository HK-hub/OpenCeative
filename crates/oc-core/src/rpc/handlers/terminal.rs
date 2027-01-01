//! 持久终端会话管理 RPC：启动、读写、缩放、列表、终止与移除。

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, TerminalIdParams, TerminalKillResult,
    TerminalListParams, TerminalListResult, TerminalReadParams, TerminalReadResult,
    TerminalRemoveResult, TerminalResizeParams, TerminalResizeResult, TerminalSessionDto,
    TerminalSpawnParams, TerminalSpawnResult, TerminalWriteParams, TerminalWriteResult,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::terminal_session::{
    MAX_TERMINAL_WRITE_BYTES, TerminalSessionError, TerminalSessionInfo, TerminalSpawnRequest,
};

impl CoreService {
    pub(in crate::rpc) async fn handle_terminal_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .terminal_sessions
            .list(params.session_id.as_deref())
            .await
        {
            Ok(sessions) => rpc_success(
                id,
                &TerminalListResult {
                    sessions: sessions.iter().map(session_dto).collect(),
                },
            ),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_spawn(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalSpawnParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Some(session_id) = &params.session_id
            && let Err(response) = self.require_terminal_session(id.clone(), session_id).await
        {
            return *response;
        }
        let request = TerminalSpawnRequest {
            session_id: params.session_id,
            name: params.name,
            program: params.program,
            args: params.args,
            cwd: params.cwd.map(std::path::PathBuf::from),
            cols: params.cols,
            rows: params.rows,
        };
        match self.harness.terminal_sessions.spawn(request).await {
            Ok(session) => rpc_success(
                id,
                &TerminalSpawnResult {
                    session: session_dto(&session),
                },
            ),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_write(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalWriteParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let data = match BASE64.decode(&params.data_base64) {
            Ok(data) => data,
            Err(error) => {
                return rpc_error(
                    id,
                    JsonRpcErrorCode::INVALID_PARAMS,
                    format!("终端输入 base64 非法：{error}"),
                );
            }
        };
        if data.len() > MAX_TERMINAL_WRITE_BYTES {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                format!("单次终端输入不能超过 {MAX_TERMINAL_WRITE_BYTES} 字节"),
            );
        }
        match self
            .harness
            .terminal_sessions
            .write(&params.terminal_id, data)
            .await
        {
            Ok(()) => rpc_success(id, &TerminalWriteResult { accepted: true }),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_read(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalReadParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let max_bytes = params.max_bytes.unwrap_or(64 * 1024);
        match self
            .harness
            .terminal_sessions
            .read(&params.terminal_id, params.after_cursor, max_bytes)
            .await
        {
            Ok(chunk) => rpc_success(
                id,
                &TerminalReadResult {
                    data_base64: BASE64.encode(chunk.data),
                    next_cursor: chunk.next_cursor,
                    total_bytes: chunk.total_bytes,
                    truncated: chunk.truncated,
                    status: chunk.status.as_str().to_owned(),
                    exit_code: chunk.exit_code,
                },
            ),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_resize(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalResizeParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .terminal_sessions
            .resize(&params.terminal_id, params.cols, params.rows)
            .await
        {
            Ok(session) => rpc_success(
                id,
                &TerminalResizeResult {
                    session: session_dto(&session),
                },
            ),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_kill(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .terminal_sessions
            .terminate(&params.terminal_id)
            .await
        {
            Ok(changed) => rpc_success(id, &TerminalKillResult { changed }),
            Err(error) => terminal_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_terminal_remove(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TerminalIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .terminal_sessions
            .remove(&params.terminal_id)
            .await
        {
            Ok(removed) => rpc_success(id, &TerminalRemoveResult { removed }),
            Err(error) => terminal_error_response(id, error),
        }
    }

    async fn require_terminal_session(
        &self,
        id: RequestId,
        session_id: &str,
    ) -> Result<(), Box<RpcResponse>> {
        match self.repositories.sessions.get_session(session_id).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::NOT_FOUND,
                error_message::NOT_FOUND,
            ))),
            Err(error) => Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error.to_string(),
            ))),
        }
    }
}

fn session_dto(session: &TerminalSessionInfo) -> TerminalSessionDto {
    TerminalSessionDto {
        id: session.id.clone(),
        session_id: session.session_id.clone(),
        name: session.name.clone(),
        program: session.program.clone(),
        args: session.args.clone(),
        cwd: session.cwd.clone(),
        cols: session.cols,
        rows: session.rows,
        status: session.status.as_str().to_owned(),
        exit_code: session.exit_code,
        created_at_ms: session.created_at_ms,
        updated_at_ms: session.updated_at_ms,
        total_bytes: session.total_bytes,
        truncated: session.truncated,
    }
}

fn terminal_error_response(id: RequestId, error: TerminalSessionError) -> RpcResponse {
    match error {
        TerminalSessionError::NotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        TerminalSessionError::InvalidRequest(_)
        | TerminalSessionError::TooManySessions(_)
        | TerminalSessionError::InputQueueFull
        | TerminalSessionError::Closed(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        TerminalSessionError::Io(_) | TerminalSessionError::Daemon(_) => {
            tracing::warn!(error = %error, "终端会话 RPC 失败");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}
