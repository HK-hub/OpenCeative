//! 后台任务管理 RPC。

use oc_protocol::{
    BackgroundKillParams, BackgroundKillResult, BackgroundListParams, BackgroundListResult,
    BackgroundOutputParams, BackgroundOutputResult, BackgroundTaskDto, JsonRpcErrorCode, RequestId,
    RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::background::{BackgroundError, BackgroundTaskSnapshot};

impl CoreService {
    pub(in crate::rpc) async fn handle_background_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: BackgroundListParams = match parse_params(id.clone(), params) {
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
        match self.harness.background.list(&params.session_id).await {
            Ok(tasks) => rpc_success(
                id,
                &BackgroundListResult {
                    tasks: tasks.iter().map(task_dto).collect(),
                },
            ),
            Err(error) => background_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_background_output(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: BackgroundOutputParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .background
            .output(&params.id, params.offset)
            .await
        {
            Ok(Some(output)) => rpc_success(
                id,
                &BackgroundOutputResult {
                    task: task_dto(&output.snapshot),
                    content: output.content,
                    next_offset: output.next_offset,
                    lost_prefix: output.lost_prefix,
                },
            ),
            Ok(None) => rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND),
            Err(error) => background_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_background_kill(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: BackgroundKillParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        rpc_success(
            id,
            &BackgroundKillResult {
                killed: self.harness.background.kill(&params.id),
            },
        )
    }
}

fn task_dto(snapshot: &BackgroundTaskSnapshot) -> BackgroundTaskDto {
    BackgroundTaskDto {
        id: snapshot.id.clone(),
        session_id: snapshot.session_id.clone(),
        command: snapshot.command.clone(),
        status: snapshot.status.as_str().to_owned(),
        exit_code: snapshot.exit_code,
        started_at_ms: snapshot.started_at_ms,
        finished_at_ms: snapshot.finished_at_ms,
        total_bytes: snapshot.total_bytes,
        output_truncated: snapshot.output_truncated,
    }
}

fn background_error_response(id: RequestId, error: BackgroundError) -> RpcResponse {
    tracing::warn!(error = %error, "后台任务 RPC 失败");
    rpc_error(
        id,
        JsonRpcErrorCode::INTERNAL_ERROR,
        error_message::INTERNAL_ERROR,
    )
}
