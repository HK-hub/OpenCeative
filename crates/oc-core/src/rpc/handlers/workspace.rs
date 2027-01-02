//! 工作区只读查询 RPC：文件搜索（`@` 文件补全）与 Git 差异查询（`/diff`）。

use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, TeamRosterParams, TeamRosterResult,
    WorkspaceGitDiffParams, WorkspaceGitDiffResult, WorkspaceSearchParams, WorkspaceSearchResult,
    WorktreeDto, WorktreeListParams, WorktreeListResult,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::workspace_diff::{
    MAX_GIT_DIFF_BYTES, WorkspaceDiffError, WorkspaceDiffRequest, validate_path_filter,
};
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

    pub(in crate::rpc) async fn handle_workspace_git_diff(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: WorkspaceGitDiffParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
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
        let differ = Arc::clone(&self.harness.workspace_differ);
        let timeout_ms = self.harness.current_settings().command_timeout_ms;
        let path = match params.path.as_deref().map(validate_path_filter).transpose() {
            Ok(path) => path,
            Err(_) => {
                return rpc_error(
                    id,
                    JsonRpcErrorCode::INVALID_PARAMS,
                    "路径必须是会话工作目录内的相对路径",
                );
            }
        };
        let request = WorkspaceDiffRequest {
            cwd: PathBuf::from(session.cwd),
            path,
            timeout_ms,
            max_bytes: MAX_GIT_DIFF_BYTES,
        };
        match differ.diff(request).await {
            Ok(output) => rpc_success(
                id,
                &WorkspaceGitDiffResult {
                    root: output.root,
                    staged: output.staged,
                    unstaged: output.unstaged,
                    untracked: output.untracked,
                    truncated: output.truncated,
                },
            ),
            Err(WorkspaceDiffError::InvalidPath(_)) => rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "路径必须是会话工作目录内的相对路径",
            ),
            Err(WorkspaceDiffError::NotGitRepository(_)) => rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "会话工作目录不是 Git 仓库",
            ),
            Err(WorkspaceDiffError::Git(error)) => {
                tracing::warn!(error = %error, "工作区 Git 差异查询失败");
                rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                )
            }
        }
    }

    pub(in crate::rpc) async fn handle_team_roster(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TeamRosterParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.harness.team.roster(&params.session_id).await {
            Ok(roster) => rpc_success(
                id,
                &TeamRosterResult {
                    name: roster.team.name,
                    lead_session_id: roster.team.lead_session_id,
                    members: roster
                        .members
                        .into_iter()
                        .map(|member| oc_protocol::TeamMemberDto {
                            session_id: member.session_id,
                            team_id: member.team_id,
                            name: member.name,
                            role: member.role,
                            status: member.status.as_str().to_owned(),
                            created_at_ms: member.created_at_ms,
                            updated_at_ms: member.updated_at_ms,
                        })
                        .collect(),
                },
            ),
            Err(error) => {
                tracing::warn!(error = %error, "团队花名册查询失败");
                rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
            }
        }
    }

    pub(in crate::rpc) async fn handle_worktree_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: WorktreeListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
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
        let cwd = PathBuf::from(session.cwd);
        match self.harness.worktree.list(&cwd).await {
            Ok(records) => rpc_success(
                id,
                &WorktreeListResult {
                    worktrees: records
                        .into_iter()
                        .map(|record| WorktreeDto {
                            id: record.id,
                            name: record.name,
                            repo_root: record.repo_root,
                            path: record.path,
                            branch: record.branch,
                            base_branch: record.base_branch,
                            task_id: record.task_id,
                            status: record.status.as_str().to_owned(),
                            created_at_ms: record.created_at_ms,
                            updated_at_ms: record.updated_at_ms,
                        })
                        .collect(),
                },
            ),
            Err(crate::harness::WorktreeError::NotGitRepository(_)) => rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "会话工作目录不是 Git 仓库",
            ),
            Err(error) => {
                tracing::warn!(error = %error, "worktree 列表查询失败");
                rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, "查询 worktree 失败")
            }
        }
    }
}
