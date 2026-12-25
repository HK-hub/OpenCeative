//! Brave Search API 适配器：仅负责 HTTP 协议与结果归一化，API Key 通过凭据端口解析。

use std::sync::Arc;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{ACCEPT, RETRY_AFTER};
use serde::Deserialize;

use crate::harness::credentials::{
    CompositeCredentialProvider, CredentialProvider, ExposeSecret, SecretString,
};
use crate::harness::execution::CancelToken;

use super::body::{BodyReadError, read_bounded_body};
use super::ports::WebSearchBackend;
use super::security::{BLOCKED_ADDRESS_MARKER, parse_public_url, public_client_builder};
use super::types::{
    WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse, WebSearchResult,
};

const PROVIDER_NAME: &str = "brave";
const ACCEPT_VALUE: &str = "application/json";
const TOKEN_HEADER: &str = "X-Subscription-Token";
const MAX_SEARCH_RESULTS: usize = 20;
const MAX_RESPONSE_BYTES: usize = 2_000_000;
const ERROR_BODY_BYTES: usize = 8_192;

/// Brave Search API 后端；默认通过凭据端口解析 API Key。
pub struct BraveWebSearchBackend {
    credentials: Arc<dyn CredentialProvider>,
    client: Result<Client, String>,
}

impl BraveWebSearchBackend {
    /// 使用凭据提供者构造默认安全客户端。
    pub fn new(credentials: Arc<dyn CredentialProvider>) -> Self {
        let client = public_client_builder()
            .build()
            .map_err(|error| error.to_string());
        Self {
            credentials,
            client,
        }
    }

    /// 使用环境变量/受限文件组合凭据提供者。
    pub fn builtin() -> Self {
        Self::new(Arc::new(CompositeCredentialProvider::builtin()))
    }

    /// 使用外部客户端（测试场景需禁用自动重定向）。
    pub fn with_client(credentials: Arc<dyn CredentialProvider>, client: Client) -> Self {
        Self {
            credentials,
            client: Ok(client),
        }
    }

    async fn search_inner(
        &self,
        client: &Client,
        request: &WebSearchRequest,
        token: &SecretString,
    ) -> Result<WebSearchResponse, WebSearchError> {
        let mut url = parse_public_url(&request.endpoint)
            .map_err(|error| WebSearchError::InvalidEndpoint(error.to_string()))?;
        url.query_pairs_mut()
            .append_pair("q", &request.query)
            .append_pair("count", &request.max_results.to_string());
        let response = client
            .get(url)
            .header(ACCEPT, ACCEPT_VALUE)
            .header(TOKEN_HEADER, token.expose_secret())
            .send()
            .await
            .map_err(map_reqwest_error)?;
        let status = response.status();
        if !status.is_success() {
            return Err(classify_error_response(response).await);
        }
        let bytes = read_bounded_body(response, MAX_RESPONSE_BYTES)
            .await
            .map_err(map_body_error)?;
        let parsed: BraveResponse = serde_json::from_slice(&bytes)
            .map_err(|error| WebSearchError::Protocol(error.to_string()))?;
        let raw_results = parsed.web.map(|web| web.results).unwrap_or_default();
        let total = raw_results.len();
        let results = raw_results
            .into_iter()
            .filter_map(normalize_result)
            .take(request.max_results)
            .collect();
        Ok(WebSearchResponse {
            provider: PROVIDER_NAME.to_owned(),
            query: request.query.clone(),
            results,
            truncated: total > request.max_results,
        })
    }
}

impl WebSearchBackend for BraveWebSearchBackend {
    fn search(
        &self,
        request: WebSearchRequest,
        mut cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(WebSearchError::Cancelled);
            }
            validate_request(&request)?;
            let token = resolve_token(self.credentials.as_ref(), &request)?;
            let client = self
                .client
                .as_ref()
                .map_err(|error| WebSearchError::Client(error.clone()))?;
            let timeout_ms = request.timeout_ms.max(1);
            let operation = self.search_inner(client, &request, &token);
            tokio::select! {
                _ = cancel.changed() => Err(WebSearchError::Cancelled),
                result = tokio::time::timeout(Duration::from_millis(timeout_ms), operation) => {
                    result.map_err(|_| WebSearchError::Timeout)?
                }
            }
        })
    }
}

fn validate_request(request: &WebSearchRequest) -> Result<(), WebSearchError> {
    if !request.provider.eq_ignore_ascii_case(PROVIDER_NAME) {
        return Err(WebSearchError::UnsupportedProvider(
            request.provider.clone(),
        ));
    }
    if request.query.trim().is_empty() {
        return Err(WebSearchError::InvalidRequest("query 不能为空".to_owned()));
    }
    if request.max_results == 0 || request.max_results > MAX_SEARCH_RESULTS {
        return Err(WebSearchError::InvalidRequest(format!(
            "max_results 必须在 1..={MAX_SEARCH_RESULTS} 范围内"
        )));
    }
    Ok(())
}

fn resolve_token(
    credentials: &dyn CredentialProvider,
    request: &WebSearchRequest,
) -> Result<SecretString, WebSearchError> {
    let reference = request
        .credential_ref
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(WebSearchError::MissingCredential)?;
    let secret = credentials
        .resolve(reference)
        .map_err(|error| WebSearchError::Credential(error.to_string()))?;
    Ok(secret)
}

async fn classify_error_response(response: reqwest::Response) -> WebSearchError {
    let status = response.status().as_u16();
    let retry_after_ms = response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_retry_after_ms);
    let message = match read_bounded_body(response, ERROR_BODY_BYTES).await {
        Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
        Err(_) => String::new(),
    };
    match status {
        401 | 403 => WebSearchError::Auth(message),
        429 => WebSearchError::RateLimited { retry_after_ms },
        _ => WebSearchError::HttpStatus { status, message },
    }
}

fn parse_retry_after_ms(value: &str) -> Option<u64> {
    value
        .trim()
        .parse::<u64>()
        .ok()
        .map(|seconds| seconds.saturating_mul(1_000))
}

fn map_reqwest_error(error: reqwest::Error) -> WebSearchError {
    if error.is_timeout() {
        return WebSearchError::Timeout;
    }
    let message = error.to_string();
    if message.contains(BLOCKED_ADDRESS_MARKER) {
        return WebSearchError::InvalidEndpoint(message);
    }
    WebSearchError::Request(message)
}

fn map_body_error(error: BodyReadError) -> WebSearchError {
    match error {
        BodyReadError::TooLarge(limit) => WebSearchError::TooLarge { limit },
        BodyReadError::Transport(message) => WebSearchError::Request(message),
    }
}

fn normalize_result(item: BraveItem) -> Option<WebSearchResult> {
    let url = item.url?.trim().to_owned();
    if url.is_empty() {
        return None;
    }
    let source = reqwest::Url::parse(&url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_owned));
    Some(WebSearchResult {
        title: item.title.unwrap_or_default().trim().to_owned(),
        url,
        description: item.description.unwrap_or_default().trim().to_owned(),
        source,
    })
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
