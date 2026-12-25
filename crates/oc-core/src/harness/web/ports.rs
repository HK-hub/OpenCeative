//! Web 抓取与搜索端口。

use crate::harness::execution::CancelToken;

use super::types::{
    WebFetchError, WebFetchRequest, WebFetchResponse, WebFuture, WebSearchError, WebSearchRequest,
    WebSearchResponse,
};

/// 网页抓取端口。
pub trait WebFetcher: Send + Sync {
    /// 抓取单个 URL，返回带预算与转换后的响应。
    fn fetch(
        &self,
        request: WebFetchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebFetchResponse, WebFetchError>>;
}

/// Web 搜索后端端口（工具只依赖此接口；内置实现由 router 按 provider 路由）。
pub trait WebSearchBackend: Send + Sync {
    /// 执行一次搜索并返回归一化结果。
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>>;
}
