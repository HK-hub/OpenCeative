//! 多搜索引擎路由：按请求 provider 分发给已注册的 `WebSearchProvider`。

use std::collections::BTreeMap;
use std::sync::Arc;

use reqwest::Client;

use crate::harness::credentials::{CompositeCredentialProvider, CredentialProvider};
use crate::harness::execution::CancelToken;

use super::super::ports::WebSearchBackend;
use super::super::types::{WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse};
use super::brave::BraveSearchProvider;
use super::duckduckgo::DuckDuckGoSearchProvider;
use super::exa::ExaSearchProvider;
use super::firecrawl::FirecrawlSearchProvider;
use super::http::SearchHttp;
use super::ids::WebSearchProviderId;
use super::perplexity::PerplexitySearchProvider;
use super::provider::{WebSearchProvider, WebSearchProviderInfo};
use super::tavily::TavilySearchProvider;

/// 组合搜索后端：持有内置/自定义 provider 并按 provider id 路由。
pub struct CompositeWebSearchBackend {
    providers: BTreeMap<WebSearchProviderId, Arc<dyn WebSearchProvider>>,
}

impl Default for CompositeWebSearchBackend {
    fn default() -> Self {
        Self::builtin()
    }
}

impl CompositeWebSearchBackend {
    /// 使用默认安全客户端与组合凭据提供者装配全部内置搜索 provider。
    pub fn builtin() -> Self {
        Self::builtin_with_http(
            Arc::new(CompositeCredentialProvider::builtin()),
            SearchHttp::builtin(),
        )
    }

    /// 使用外部客户端装配全部内置 provider（测试或显式代理场景）。
    pub fn builtin_with_client(credentials: Arc<dyn CredentialProvider>, client: Client) -> Self {
        Self::builtin_with_http(credentials, SearchHttp::from_client(client))
    }

    fn builtin_with_http(credentials: Arc<dyn CredentialProvider>, http: SearchHttp) -> Self {
        let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
            Arc::new(DuckDuckGoSearchProvider::with_http(http.clone())),
            Arc::new(BraveSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(TavilySearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(ExaSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(FirecrawlSearchProvider::with_http(
                Arc::clone(&credentials),
                http.clone(),
            )),
            Arc::new(PerplexitySearchProvider::with_http(credentials, http)),
        ];
        let providers = providers
            .into_iter()
            .map(|provider| (provider.id(), provider))
            .collect();
        Self { providers }
    }

    /// 从显式 provider 列表构造路由；重复 id 返回 `DuplicateProvider`。
    pub fn from_providers<I>(providers: I) -> Result<Self, WebSearchError>
    where
        I: IntoIterator<Item = Arc<dyn WebSearchProvider>>,
    {
        let mut registered = BTreeMap::new();
        for provider in providers {
            let id = provider.id();
            if registered.insert(id, provider).is_some() {
                return Err(WebSearchError::DuplicateProvider(id.as_str().to_owned()));
            }
        }
        Ok(Self {
            providers: registered,
        })
    }

    /// 列出当前注册的 provider 元数据（按稳定 id 排序）。
    pub fn providers(&self) -> Vec<WebSearchProviderInfo> {
        self.providers
            .keys()
            .copied()
            .map(WebSearchProviderInfo::from)
            .collect()
    }
}

impl WebSearchBackend for CompositeWebSearchBackend {
    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            let Some(id) = WebSearchProviderId::parse(&request.provider) else {
                return Err(WebSearchError::UnsupportedProvider(
                    request.provider.clone(),
                ));
            };
            let Some(provider) = self.providers.get(&id) else {
                return Err(WebSearchError::UnsupportedProvider(
                    request.provider.clone(),
                ));
            };
            provider.search(request, cancel).await
        })
    }
}
