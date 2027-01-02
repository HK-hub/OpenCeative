//! 工作区只读查询（文件搜索与 Git 差异）的类型化方法。

use oc_protocol::{
    WorkspaceFileMatch, WorkspaceGitDiffParams, WorkspaceGitDiffResult, WorkspaceSearchParams,
    WorkspaceSearchResult, WorktreeDto, WorktreeListParams, WorktreeListResult, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 在会话工作区中搜索匹配 `query` 的文件（用于 `@` 文件补全）。
    pub async fn search_files(
        &self,
        session_id: &str,
        query: &str,
        limit: Option<u32>,
    ) -> Result<Vec<WorkspaceFileMatch>, ClientError> {
        let result: WorkspaceSearchResult = self
            .call(
                methods::WORKSPACE_SEARCH_FILES,
                &WorkspaceSearchParams {
                    session_id: session_id.to_owned(),
                    query: query.to_owned(),
                    limit,
                },
            )
            .await?;
        Ok(result.files)
    }

    /// 查询会话工作区相对 `HEAD` 的只读统一 diff 与未跟踪文件列表。
    ///
    /// `path` 为可选的相对路径过滤；服务端会校验越界与截断上限。
    pub async fn git_diff(
        &self,
        session_id: &str,
        path: Option<&str>,
    ) -> Result<WorkspaceGitDiffResult, ClientError> {
        self.call(
            methods::WORKSPACE_GIT_DIFF,
            &WorkspaceGitDiffParams {
                session_id: session_id.to_owned(),
                path: path.map(str::to_owned),
            },
        )
        .await
    }

    /// 列出会话所在 Git 仓库的全部 worktree 记录（只读）。
    ///
    /// 非 Git 仓库由 Core 返回可读错误；客户端不得自行调用 Git 或读取文件系统。
    pub async fn list_worktrees(&self, session_id: &str) -> Result<Vec<WorktreeDto>, ClientError> {
        let result: WorktreeListResult = self
            .call(
                methods::WORKTREE_LIST,
                &WorktreeListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.worktrees)
    }
}
