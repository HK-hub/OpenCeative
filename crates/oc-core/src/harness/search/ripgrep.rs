//! 基于 ripgrep 引擎的默认搜索后端。

use crate::harness::execution::CancelToken;

use super::glob::glob_sync;
use super::grep::grep_sync;
use super::types::{
    GlobRequest, GlobResult, GrepRequest, GrepResult, SearchBackend, SearchError, SearchFuture,
};

/// 基于 ripgrep 引擎（`ignore` + `grep-searcher` + `grep-regex`）的默认搜索后端。
#[derive(Debug, Default, Clone, Copy)]
pub struct RipgrepSearch;

impl SearchBackend for RipgrepSearch {
    fn grep(
        &self,
        request: GrepRequest,
        cancel: CancelToken,
    ) -> SearchFuture<'_, Result<GrepResult, SearchError>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || grep_sync(request, cancel))
                .await
                .map_err(|error| SearchError::Io(format!("内容搜索任务失败：{error}")))?
        })
    }

    fn glob(
        &self,
        request: GlobRequest,
        cancel: CancelToken,
    ) -> SearchFuture<'_, Result<GlobResult, SearchError>> {
        Box::pin(async move {
            tokio::task::spawn_blocking(move || glob_sync(request, cancel))
                .await
                .map_err(|error| SearchError::Io(format!("文件搜索任务失败：{error}")))?
        })
    }
}
