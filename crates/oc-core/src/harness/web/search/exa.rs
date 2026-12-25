//! Exa Search API provider：POST JSON、x-api-key 认证与 highlights 归一化。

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
const API_KEY_HEADER: &str = "x-api-key";
const SEARCH_TYPE_AUTO: &str = "auto";
const MAX_HIGHLIGHTS: usize = 3;

/// Exa Search API provider。
pub struct ExaSearchProvider {
    credentials: Arc<dyn CredentialProvider>,
    http: SearchHttp,
}

impl ExaSearchProvider {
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
        validate_request(&request, WebSearchProviderId::Exa)?;
        let token = resolve_credential(self.credentials.as_ref(), &request)?;
        let url = parse_endpoint(&request.endpoint)?;
        let body = ExaRequest {
            query: request.query.clone(),
            num_results: request.max_results,
            search_type: SEARCH_TYPE_AUTO,
            contents: ExaContents { highlights: true },
        };
        let response = self
            .http
            .client()?
            .post(url)
            .header(ACCEPT, ACCEPT_VALUE)
            .header(API_KEY_HEADER, token.expose_secret())
            .json(&body)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let parsed: ExaResponse = read_success_json(response).await?;
        let results = parsed
            .results
            .into_iter()
            .filter_map(|item| {
                let description = describe_item(&item);
                normalize_result(
                    item.title.as_deref(),
                    item.url.as_deref().unwrap_or_default(),
                    Some(&description),
                )
            })
            .collect();
        Ok(finalize_results(
            WebSearchProviderId::Exa,
            request.query,
            results,
            request.max_results,
        ))
    }
}

impl WebSearchProvider for ExaSearchProvider {
    fn id(&self) -> WebSearchProviderId {
        WebSearchProviderId::Exa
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

fn describe_item(item: &ExaItem) -> String {
    let highlights: Vec<&str> = item
        .highlights
        .iter()
        .map(|value| value.trim())
        .filter(|value| !value.is_empty())
        .take(MAX_HIGHLIGHTS)
        .collect();
    if !highlights.is_empty() {
        return highlights.join(" … ");
    }
    item.summary
        .as_deref()
        .or(item.text.as_deref())
        .unwrap_or_default()
        .trim()
        .to_owned()
}

#[derive(Debug, Serialize)]
struct ExaRequest {
    query: String,
    #[serde(rename = "numResults")]
    num_results: usize,
    #[serde(rename = "type")]
    search_type: &'static str,
    contents: ExaContents,
}

#[derive(Debug, Serialize)]
struct ExaContents {
    highlights: bool,
}

#[derive(Debug, Deserialize)]
struct ExaResponse {
    #[serde(default)]
    results: Vec<ExaItem>,
}

#[derive(Debug, Deserialize)]
struct ExaItem {
    title: Option<String>,
    url: Option<String>,
    #[serde(default)]
    highlights: Vec<String>,
    summary: Option<String>,
    text: Option<String>,
}
