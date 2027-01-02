//! 工作区只读查询 RPC：文件搜索（`@` 文件补全）与 Git 差异查询（`/diff`）。

use std::path::PathBuf;
use std::sync::Arc;

use futures_util::stream::{self, StreamExt};
use oc_protocol::{
    JsonRpcErrorCode, RequestId, RpcResponse, TeamRosterParams, TeamRosterResult,
    WorkspaceGitDiffParams, WorkspaceGitDiffResult, WorkspaceRepositoryDiff,
    WorkspaceRepositoryDiffSkip, WorkspaceSearchParams, WorkspaceSearchResult, WorktreeDto,
    WorktreeListParams, WorktreeListResult, workspace as workspace_constants,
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
        let settings = self.harness.current_settings();
        let timeout_ms = settings.command_timeout_ms;
        let concurrency = settings.max_parallel_tool_calls.max(1);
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
        let candidates: Vec<String> = std::iter::once(session.cwd)
            .chain(session.additional_dirs)
            .collect();
        let results = stream::iter(candidates.into_iter().map(|candidate| {
            let differ = Arc::clone(&differ);
            let path = path.clone();
            async move {
                let request = WorkspaceDiffRequest {
                    cwd: PathBuf::from(&candidate),
                    path,
                    timeout_ms,
                    max_bytes: MAX_GIT_DIFF_BYTES,
                };
                (candidate, differ.diff(request).await)
            }
        }))
        .buffered(concurrency)
        .collect::<Vec<_>>()
        .await;
        let mut repositories = Vec::new();
        let mut skipped = Vec::new();
        let mut seen_roots = std::collections::BTreeSet::new();
        let mut primary_git_error = None;
        for (index, (candidate, result)) in results.into_iter().enumerate() {
            match result {
                Ok(output) => {
                    if seen_roots.insert(output.root.clone()) {
                        repositories.push(WorkspaceRepositoryDiff {
                            root: output.root,
                            staged: output.staged,
                            unstaged: output.unstaged,
                            untracked: output.untracked,
                            truncated: output.truncated,
                        });
                    }
                }
                Err(WorkspaceDiffError::InvalidPath(_)) => {
                    return rpc_error(
                        id,
                        JsonRpcErrorCode::INVALID_PARAMS,
                        "路径必须是会话工作目录内的相对路径",
                    );
                }
                Err(WorkspaceDiffError::NotGitRepository(_)) => {
                    skipped.push(WorkspaceRepositoryDiffSkip {
                        path: candidate,
                        reason: workspace_constants::DIFF_SKIP_NOT_GIT_REPOSITORY.to_owned(),
                    });
                }
                Err(WorkspaceDiffError::Git(error)) => {
                    tracing::warn!(error = %error, path = %candidate, "工作区 Git 差异查询失败");
                    if index == 0 {
                        primary_git_error = Some(error);
                    }
                    skipped.push(WorkspaceRepositoryDiffSkip {
                        path: candidate,
                        reason: workspace_constants::DIFF_SKIP_GIT_ERROR.to_owned(),
                    });
                }
            }
        }
        if repositories.is_empty() {
            if let Some(error) = primary_git_error {
                tracing::warn!(error = %error, "主工作区 Git 差异查询失败");
                return rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                );
            }
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                "会话工作目录及其附加目录中没有 Git 仓库",
            );
        }
        rpc_success(
            id,
            &WorkspaceGitDiffResult {
                repositories,
                skipped,
            },
        )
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
