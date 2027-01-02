//! 用户显式 Shell 模式 RPC：执行、取消与错误映射。

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, SessionShellCancelParams, SessionShellCancelResult,
    SessionShellParams, SessionShellResult, SessionShellStatus,
};
use serde_json::Value;

use super::super::response::{
    harness_error_response, parse_params, rpc_error, rpc_success, store_error_response,
};
use super::super::service::CoreService;
use crate::harness::shell::{ShellError, UserShellRequest, UserShellStatus};

impl CoreService {
    pub(in crate::rpc) async fn handle_session_shell(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionShellParams = match parse_params(id.clone(), params) {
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
        let request = UserShellRequest {
            session_id: params.session_id,
            shell_id: params.shell_id,
            command: params.command,
            lease_epoch: params.lease_epoch,
        };
        match self.harness.shell.execute(request).await {
            Ok(result) => rpc_success(
                id,
                &SessionShellResult {
                    shell_id: result.shell_id,
                    status: map_status(result.status),
                    output: result.output,
                },
            ),
            Err(error) => shell_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_shell_cancel(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionShellCancelParams = match parse_params(id.clone(), params) {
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
        let cancel_requested = self
            .harness
            .shell
            .cancel(&params.session_id, &params.shell_id);
        rpc_success(id, &SessionShellCancelResult { cancel_requested })
    }
}

fn map_status(status: UserShellStatus) -> SessionShellStatus {
    match status {
        UserShellStatus::Completed => SessionShellStatus::Completed,
        UserShellStatus::Failed => SessionShellStatus::Failed,
        UserShellStatus::Cancelled => SessionShellStatus::Cancelled,
    }
}

fn shell_error_response(id: RequestId, error: ShellError) -> RpcResponse {
    match error {
        ShellError::SessionNotFound => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        ShellError::Disabled
        | ShellError::InvalidRequest(_)
        | ShellError::TooManyRunning { .. } => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        ShellError::Store(error) => store_error_response(id, error),
        ShellError::Harness(error) => harness_error_response(id, error),
        ShellError::Settings(error) => {
            rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, error.to_string())
        }
    }
}
