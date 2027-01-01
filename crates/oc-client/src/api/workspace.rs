//! 工作区只读查询（文件搜索）的类型化方法。

use oc_protocol::{WorkspaceFileMatch, WorkspaceSearchParams, WorkspaceSearchResult, methods};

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
}
