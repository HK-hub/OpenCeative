//! Tavily Search API provider：POST JSON、Bearer 认证与结果归一化。

use std::sync::Arc;

use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::{Deserialize, Serialize};

use crate::harness::credentials::{CredentialProvider, ExposeSecret};
use crate::harness::execution::CancelToken;

use super::super::types::{WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse};
use super::common::{
    credential_available, execute_budgeted, finalize_results, map_reqwest_error, normalize_result,
    parse_endpoint, read_success_json, resolve_credential, search_future, validate_request,
};
use super::http::SearchHttp;
use super::ids::WebSearchProviderId;
use super::provider::WebSearchProvider;

const ACCEPT_VALUE: &str = "application/json";
const SEARCH_DEPTH_BASIC: &str = "basic";

/// Tavily Search API provider。
pub struct TavilySearchProvider {
    credentials: Arc<dyn CredentialProvider>,
    http: SearchHttp,
}

impl TavilySearchProvider {
    /// 使用凭据端口与默认安全客户端创建 provider。
    pub fn new(credentials: Arc<dyn CredentialProvider>) -> Self {
        Self {
            credentials,
            http: SearchHttp::builtin(),
        }
    }

    /// 使用外部 HTTP 客户端（测试或显式代理场景）创建 provider。
    pub fn with_client(credentials: Arc<dyn CredentialProvider>, client: Client) -> Self {
        Self {
            credentials,
            http: SearchHttp::from_client(client),
        }
    }

    pub(super) fn with_http(credentials: Arc<dyn CredentialProvider>, http: SearchHttp) -> Self {
        Self { credentials, http }
    }

    async fn run(&self, request: WebSearchRequest) -> Result<WebSearchResponse, WebSearchError> {
        validate_request(&request, WebSearchProviderId::Tavily)?;
        let token = resolve_credential(self.credentials.as_ref(), &request)?;
        let url = parse_endpoint(&request.endpoint)?;
        let body = TavilyRequest {
            query: request.query.clone(),
            max_results: request.max_results,
            search_depth: SEARCH_DEPTH_BASIC,
            include_answer: false,
        };
        let response = self
            .http
            .client()?
            .post(url)
            .header(ACCEPT, ACCEPT_VALUE)
            .bearer_auth(token.expose_secret())
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let parsed: TavilyResponse = read_success_json(response).await?;
        let results = parsed
            .results
            .into_iter()
            .filter_map(|item| {
                let description = item.content.or(item.snippet);
                normalize_result(
                    item.title.as_deref(),
                    item.url.as_deref().unwrap_or_default(),
                    description.as_deref(),
                )
            })
            .collect();
        Ok(finalize_results(
            WebSearchProviderId::Tavily,
            request.query,
            results,
            request.max_results,
        ))
    }
}

impl WebSearchProvider for TavilySearchProvider {
    fn id(&self) -> WebSearchProviderId {
        WebSearchProviderId::Tavily
    }

    fn is_available(&self, request: &WebSearchRequest) -> bool {
        credential_available(self.credentials.as_ref(), request)
    }

    fn search(
        &self,
        request: WebSearchRequest,
        cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        let timeout_ms = request.timeout_ms;
        search_future(async move { execute_budgeted(self.run(request), cancel, timeout_ms).await })
    }
}

#[derive(Debug, Serialize)]
struct TavilyRequest {
    query: String,
    max_results: usize,
    search_depth: &'static str,
    include_answer: bool,
}

#[derive(Debug, Deserialize)]
struct TavilyResponse {
    #[serde(default)]
    results: Vec<TavilyItem>,
}

#[derive(Debug, Deserialize)]
struct TavilyItem {
    title: Option<String>,
    url: Option<String>,
    content: Option<String>,
    #[serde(default)]
    snippet: Option<String>,
}
