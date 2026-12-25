//! 搜索适配器共享逻辑：请求校验、凭据、预算、错误分类与结果归一化。

use std::future::Future;
use std::time::Duration;

use reqwest::Response;
use reqwest::header::RETRY_AFTER;
use serde::de::DeserializeOwned;

use crate::harness::credentials::{CredentialProvider, SecretString};
use crate::harness::execution::CancelToken;

use super::super::body::{BodyReadError, read_bounded_body};
use super::super::security::{BLOCKED_ADDRESS_MARKER, parse_public_url};
use super::super::types::{
    WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse, WebSearchResult,
};
use super::ids::{MAX_WEB_SEARCH_RESULTS, WebSearchProviderId};

pub(super) const MAX_SEARCH_RESPONSE_BYTES: usize = 2_000_000;
pub(super) const ERROR_BODY_BYTES: usize = 8_192;

pub(super) fn parse_endpoint(raw: &str) -> Result<reqwest::Url, WebSearchError> {
    parse_public_url(raw).map_err(|error| WebSearchError::InvalidEndpoint(error.to_string()))
}

pub(super) fn validate_request(
    request: &WebSearchRequest,
    expected: WebSearchProviderId,
) -> Result<(), WebSearchError> {
    if WebSearchProviderId::parse(&request.provider) != Some(expected) {
        return Err(WebSearchError::UnsupportedProvider(
            request.provider.clone(),
        ));
    }
    if request.query.trim().is_empty() {
        return Err(WebSearchError::InvalidRequest("query 不能为空".to_owned()));
    }
    if request.max_results == 0 || request.max_results > MAX_WEB_SEARCH_RESULTS {
        return Err(WebSearchError::InvalidRequest(format!(
            "max_results 必须在 1..={MAX_WEB_SEARCH_RESULTS} 范围内"
        )));
    }
    Ok(())
}

pub(super) fn resolve_credential(
    credentials: &dyn CredentialProvider,
    request: &WebSearchRequest,
) -> Result<SecretString, WebSearchError> {
    let reference = request
        .credential_ref
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(WebSearchError::MissingCredential)?;
    credentials
        .resolve(reference)
        .map_err(|error| WebSearchError::Credential(error.to_string()))
}

pub(super) fn credential_available(
    credentials: &dyn CredentialProvider,
    request: &WebSearchRequest,
) -> bool {
    request
        .credential_ref
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .is_some_and(|reference| credentials.resolve(reference).is_ok())
}

pub(super) async fn execute_budgeted<F>(
    operation: F,
    mut cancel: CancelToken,
    timeout_ms: u64,
) -> Result<WebSearchResponse, WebSearchError>
where
    F: Future<Output = Result<WebSearchResponse, WebSearchError>>,
{
    if *cancel.borrow() {
        return Err(WebSearchError::Cancelled);
    }
    tokio::select! {
        _ = cancel.changed() => Err(WebSearchError::Cancelled),
        result = tokio::time::timeout(Duration::from_millis(timeout_ms.max(1)), operation) => {
            result.map_err(|_| WebSearchError::Timeout)?
        }
    }
}

pub(super) fn search_future<'a, F>(
    future: F,
) -> WebFuture<'a, Result<WebSearchResponse, WebSearchError>>
where
    F: Future<Output = Result<WebSearchResponse, WebSearchError>> + Send + 'a,
{
    Box::pin(future)
}

pub(super) async fn read_success_json<T: DeserializeOwned>(
    response: Response,
) -> Result<T, WebSearchError> {
    if !response.status().is_success() {
        return Err(classify_error_response(response).await);
    }
    let bytes = read_bounded_body(response, MAX_SEARCH_RESPONSE_BYTES)
        .await
        .map_err(map_body_error)?;
    serde_json::from_slice(&bytes).map_err(|error| WebSearchError::Protocol(error.to_string()))
}

pub(super) async fn classify_error_response(response: Response) -> WebSearchError {
    let status = response.status().as_u16();
    let retry_after_ms = retry_after_ms(&response);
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

pub(super) fn retry_after_ms(response: &Response) -> Option<u64> {
    response
        .headers()
        .get(RETRY_AFTER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map(|seconds| seconds.saturating_mul(1_000))
}

pub(super) fn map_reqwest_error(error: reqwest::Error) -> WebSearchError {
    if error.is_timeout() {
        return WebSearchError::Timeout;
    }
    let message = error.to_string();
    if message.contains(BLOCKED_ADDRESS_MARKER) {
        return WebSearchError::InvalidEndpoint(message);
    }
    WebSearchError::Request(message)
}

pub(super) fn map_body_error(error: BodyReadError) -> WebSearchError {
    match error {
        BodyReadError::TooLarge(limit) => WebSearchError::TooLarge { limit },
        BodyReadError::Transport(message) => WebSearchError::Request(message),
    }
}

pub(super) fn normalize_result(
    title: Option<&str>,
    url: &str,
    description: Option<&str>,
) -> Option<WebSearchResult> {
    let url = url.trim();
    if url.is_empty() {
        return None;
    }
    let source = reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| parsed.host_str().map(str::to_owned));
    Some(WebSearchResult {
        title: title.unwrap_or_default().trim().to_owned(),
        url: url.to_owned(),
        description: description.unwrap_or_default().trim().to_owned(),
        source,
    })
}

pub(super) fn finalize_results(
    provider: WebSearchProviderId,
    query: String,
    mut results: Vec<WebSearchResult>,
    max_results: usize,
) -> WebSearchResponse {
    let truncated = results.len() > max_results;
    results.truncate(max_results);
    WebSearchResponse {
        provider: provider.as_str().to_owned(),
        query,
        results,
        truncated,
    }
}
