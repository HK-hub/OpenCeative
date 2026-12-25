//! Brave Search API provider：GET 查询、订阅令牌认证与结果归一化。

use std::sync::Arc;

use reqwest::Client;
use reqwest::header::ACCEPT;
use serde::Deserialize;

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
const TOKEN_HEADER: &str = "X-Subscription-Token";

/// Brave Search API provider。
pub struct BraveSearchProvider {
    credentials: Arc<dyn CredentialProvider>,
    http: SearchHttp,
}

impl BraveSearchProvider {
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
        validate_request(&request, WebSearchProviderId::Brave)?;
        let token = resolve_credential(self.credentials.as_ref(), &request)?;
        let mut url = parse_endpoint(&request.endpoint)?;
        url.query_pairs_mut()
            .append_pair("q", &request.query)
            .append_pair("count", &request.max_results.to_string());
        let response = self
            .http
            .client()?
            .get(url)
            .header(ACCEPT, ACCEPT_VALUE)
            .header(TOKEN_HEADER, token.expose_secret())
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let parsed: BraveResponse = read_success_json(response).await?;
        let results = parsed
            .web
            .map(|web| web.results)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|item| {
                normalize_result(
                    item.title.as_deref(),
                    item.url.as_deref().unwrap_or_default(),
                    item.description.as_deref(),
                )
            })
            .collect();
        Ok(finalize_results(
            WebSearchProviderId::Brave,
            request.query,
            results,
            request.max_results,
        ))
    }
}

impl WebSearchProvider for BraveSearchProvider {
    fn id(&self) -> WebSearchProviderId {
        WebSearchProviderId::Brave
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

#[derive(Debug, Deserialize)]
struct BraveResponse {
    web: Option<BraveWeb>,
}

#[derive(Debug, Deserialize)]
struct BraveWeb {
    #[serde(default)]
    results: Vec<BraveItem>,
}

#[derive(Debug, Deserialize)]
struct BraveItem {
    title: Option<String>,
    url: Option<String>,
    description: Option<String>,
}
