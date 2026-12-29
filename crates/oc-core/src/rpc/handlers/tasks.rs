//! 任务板管理 RPC。

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, TaskDeleteParams, TaskDeleteResult, TaskItemDto,
    TaskListParams, TaskListResult,
};
use serde_json::Value;

use crate::harness::tasks::{TaskItem, TaskStatus};

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;

const INVALID_STATUS: &str = "status 只能是 pending/in_progress/completed";

impl CoreService {
    pub(in crate::rpc) async fn handle_task_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TaskListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let status_filter = match params.status {
            Some(status) => match TaskStatus::parse(&status) {
                Some(status) => Some(status),
                None => {
                    return rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, INVALID_STATUS);
                }
            },
            None => None,
        };
        if let Err(error) = ensure_session(self, &params.session_id).await {
            return error.into_response(id);
        }
        match self.repositories.tasks.list(&params.session_id).await {
            Ok(mut tasks) => {
                if let Some(status) = status_filter {
                    tasks.retain(|task| task.status == status);
                }
                rpc_success(
                    id,
                    &TaskListResult {
                        tasks: tasks.into_iter().map(to_dto).collect(),
                    },
                )
            }
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_task_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TaskDeleteParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .tasks
            .delete(&params.session_id, &params.id)
            .await
        {
            Ok(deleted) => rpc_success(id, &TaskDeleteResult { deleted }),
            Err(error) => store_error_response(id, error),
        }
    }
}

enum SessionCheckError {
    NotFound,
    Store(crate::domain::error::StoreError),
}

impl SessionCheckError {
    fn into_response(self, id: RequestId) -> RpcResponse {
        match self {
            Self::NotFound => rpc_error(
                id,
                JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
            Self::Store(error) => store_error_response(id, error),
        }
    }
}

async fn ensure_session(service: &CoreService, session_id: &str) -> Result<(), SessionCheckError> {
    match service.repositories.sessions.get_session(session_id).await {
        Ok(Some(_)) => Ok(()),
        Ok(None) => Err(SessionCheckError::NotFound),
        Err(error) => Err(SessionCheckError::Store(error)),
    }
}

fn to_dto(task: TaskItem) -> TaskItemDto {
    TaskItemDto {
        id: task.id,
        session_id: task.session_id,
        subject: task.subject,
        description: task.description,
        status: task.status.as_str().to_owned(),
        owner: task.owner.map(|owner| owner.label().to_owned()),
        worktree: task.worktree,
        blocked_by: task.blocked_by,
        revision: task.revision,
        created_at_ms: task.created_at_ms,
        updated_at_ms: task.updated_at_ms,
    }
}
