//! 会话检查点 RPC：创建、列表、预览、恢复与删除。

use oc_protocol::{
    CheckpointCreateParams, CheckpointCreateResult, CheckpointDeleteParams, CheckpointDeleteResult,
    CheckpointListParams, CheckpointListResult, CheckpointPreviewParams, CheckpointRestoreParams,
    CheckpointRestoreResult, JsonRpcErrorCode, RequestId, RpcResponse,
};
use serde_json::Value;

use crate::harness::checkpoint::{CheckpointError, RestoreCheckpointRequest};

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_checkpoint_create(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CheckpointCreateParams = match parse_params(id.clone(), params) {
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
            .checkpoints
            .create_manual(&params.session_id, params.label)
            .await
        {
            Ok(record) => rpc_success(
                id,
                &CheckpointCreateResult {
                    checkpoint: record.to_summary(),
                },
            ),
            Err(error) => checkpoint_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_checkpoint_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CheckpointListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.checkpoints.list(&params.session_id).await {
            Ok(records) => rpc_success(
                id,
                &CheckpointListResult {
                    checkpoints: records.iter().map(|record| record.to_summary()).collect(),
                },
            ),
            Err(error) => checkpoint_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_checkpoint_preview(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CheckpointPreviewParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .checkpoints
            .preview(&params.session_id, &params.checkpoint_id)
            .await
        {
            Ok(preview) => rpc_success(id, &preview),
            Err(error) => checkpoint_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_checkpoint_restore(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CheckpointRestoreParams = match parse_params(id.clone(), params) {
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
            .checkpoints
            .restore(RestoreCheckpointRequest {
                session_id: params.session_id,
                checkpoint_id: params.checkpoint_id,
                restore_conversation: params.restore_conversation,
                restore_workspace: params.restore_workspace,
                restore_todos: params.restore_todos,
            })
            .await
        {
            Ok(outcome) => rpc_success(
                id,
                &CheckpointRestoreResult {
                    checkpoint: outcome.checkpoint.to_summary(),
                    safety_checkpoint_id: outcome.safety_checkpoint_id,
                    restore_conversation: outcome.restore_conversation,
                    restore_workspace: outcome.restore_workspace,
                    restore_todos: outcome.restore_todos,
                    new_head_message_id: outcome.new_head_message_id,
                    workspace_restore_status: outcome.workspace_restore_status,
                    changed_files: outcome.changed_files,
                    deleted_files: outcome.deleted_files,
                    skipped_files: outcome.skipped_files,
                },
            ),
            Err(error) => checkpoint_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_checkpoint_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CheckpointDeleteParams = match parse_params(id.clone(), params) {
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
            .checkpoints
            .delete(&params.session_id, &params.checkpoint_id)
            .await
        {
            Ok(deleted) => rpc_success(id, &CheckpointDeleteResult { deleted }),
            Err(error) => checkpoint_error_response(id, error),
        }
    }
}

fn checkpoint_error_response(id: RequestId, error: CheckpointError) -> RpcResponse {
    match error {
        CheckpointError::Store(error) => store_error_response(id, error),
        CheckpointError::SessionNotFound(_) | CheckpointError::NotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        CheckpointError::Conflict(_) => {
            rpc_error(id, JsonRpcErrorCode::CONFLICT, error.to_string())
        }
        CheckpointError::InvalidArguments(_)
        | CheckpointError::Disabled
        | CheckpointError::TooBroad(_)
        | CheckpointError::BudgetExceeded(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        CheckpointError::Workspace(_) | CheckpointError::Timeout(_) => {
            rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, error.to_string())
        }
        CheckpointError::Settings(_) | CheckpointError::Json(_) => rpc_error(
            id,
            JsonRpcErrorCode::INTERNAL_ERROR,
            crate::constants::error_message::INTERNAL_ERROR,
        ),
    }
}
