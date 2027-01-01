//! 工作区只读查询 RPC：文件搜索（客户端 `@` 文件补全）。

use std::path::PathBuf;

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, WorkspaceSearchParams, WorkspaceSearchResult,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::workspace_search::{
    DEFAULT_WORKSPACE_SEARCH_LIMIT, MAX_WORKSPACE_QUERY_CHARS, MAX_WORKSPACE_SEARCH_LIMIT,
    WorkspaceSearchError,
};

impl CoreService {
    pub(in crate::rpc) async fn handle_workspace_search_files(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: WorkspaceSearchParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if params.query.chars().count() > MAX_WORKSPACE_QUERY_CHARS {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                format!("查询不能超过 {MAX_WORKSPACE_QUERY_CHARS} 个字符"),
            );
        }
        let session = match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => {
                return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND);
            }
            Err(error) => return store_error_response(id, error),
        };
        let limit = params
            .limit
            .map(|value| usize::try_from(value).unwrap_or(MAX_WORKSPACE_SEARCH_LIMIT))
            .unwrap_or(DEFAULT_WORKSPACE_SEARCH_LIMIT)
            .clamp(1, MAX_WORKSPACE_SEARCH_LIMIT);
        let searcher = std::sync::Arc::clone(&self.harness.workspace_searcher);
        let root = PathBuf::from(session.cwd);
        let query = params.query;
        match tokio::task::spawn_blocking(move || searcher.search(&root, &query, limit)).await {
            Ok(Ok(files)) => rpc_success(id, &WorkspaceSearchResult { files }),
            Ok(Err(WorkspaceSearchError::InvalidRoot(_))) => {
                rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, "会话工作目录不可用")
            }
            Ok(Err(WorkspaceSearchError::Io(error))) => {
                tracing::warn!(error = %error, "工作区文件搜索失败");
                rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                )
            }
            Err(error) => {
                tracing::warn!(error = %error, "工作区文件搜索任务失败");
                rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                )
            }
        }
    }
}
