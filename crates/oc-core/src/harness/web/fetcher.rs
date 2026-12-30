//! 基于 `reqwest` 的安全网页抓取器：SSRF 防护、手动重定向校验、预算与 HTML 转换。

use std::num::NonZeroUsize;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use lru::LruCache;
use reqwest::Client;
use reqwest::header::{ACCEPT, CONTENT_TYPE, LOCATION, USER_AGENT};

use crate::harness::execution::CancelToken;

use super::body::{BodyReadError, read_bounded_body, truncate_chars};
use super::html::html_to_markdown;
use super::ports::WebFetcher;
use super::security::{
    BLOCKED_ADDRESS_MARKER, parse_public_url, public_client_builder, validate_public_url,
};
use super::types::{WebFetchError, WebFetchRequest, WebFetchResponse, WebFuture};

const ACCEPT_VALUE: &str =
    "text/markdown, text/html;q=0.9, text/plain;q=0.8, application/json;q=0.6, */*;q=0.1";
const REDIRECT_STATUSES: [u16; 5] = [301, 302, 303, 307, 308];
const CACHE_CAPACITY: usize = 64;
const CACHE_TTL: Duration = Duration::from_secs(15 * 60);
const CACHE_KEY_SEPARATOR: char = '\u{1f}';

#[derive(Clone)]
struct CachedResponse {
    stored_at: Instant,
    response: WebFetchResponse,
}

/// 基于 reqwest 的默认网页抓取器。
pub struct ReqwestWebFetcher {
    client: Result<Client, String>,
    cache: Mutex<LruCache<String, CachedResponse>>,
}

impl Default for ReqwestWebFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ReqwestWebFetcher {
    /// 创建带公网 DNS 校验、禁用自动重定向的默认客户端。
    pub fn new() -> Self {
        let client = public_client_builder()
            .build()
            .map_err(|error| error.to_string());
        Self {
            client,
            cache: new_cache(),
        }
    }

    /// 使用外部客户端（测试或代理场景）；重定向仍由本适配器手动校验。
    pub fn with_client(client: Client) -> Self {
        Self {
            client: Ok(client),
            cache: new_cache(),
        }
    }

    fn cached(&self, key: &str) -> Option<WebFetchResponse> {
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        let entry = cache.get(key)?;
        if entry.stored_at.elapsed() <= CACHE_TTL {
            return Some(entry.response.clone());
        }
        cache.pop(key);
        None
    }

    fn store(&self, key: String, response: &WebFetchResponse) {
        if response.status >= 400 {
            return;
        }
        let entry = CachedResponse {
            stored_at: Instant::now(),
            response: response.clone(),
        };
        self.cache
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .put(key, entry);
    }

    async fn fetch_with_redirects(
        &self,
        client: &Client,
        request: &WebFetchRequest,
    ) -> Result<WebFetchResponse, WebFetchError> {
        let mut current = parse_public_url(&request.url)?;
        let mut redirects = 0u32;
        loop {
            let response = client
                .get(current.clone())
                .header(USER_AGENT, &request.user_agent)
                .header(ACCEPT, ACCEPT_VALUE)
                .send()
                .await
                .map_err(map_reqwest_error)?;
            if let Some(next) =
                redirect_target(&response, &current, redirects, request.max_redirects)?
            {
                current = next;
                redirects = redirects.saturating_add(1);
                continue;
            }
            return read_response(
                response,
                current.to_string(),
                request.max_bytes,
                request.max_chars,
            )
            .await;
        }
    }
}

impl WebFetcher for ReqwestWebFetcher {
    fn fetch(
        &self,
        request: WebFetchRequest,
        mut cancel: CancelToken,
    ) -> WebFuture<'_, Result<WebFetchResponse, WebFetchError>> {
        Box::pin(async move {
            if *cancel.borrow() {
                return Err(WebFetchError::Cancelled);
            }
            let client = self
                .client
                .as_ref()
                .map_err(|error| WebFetchError::Client(error.clone()))?;
            let key = cache_key(&request);
            if let Some(response) = self.cached(&key) {
                return Ok(response);
            }
            let timeout_ms = request.timeout_ms.max(1);
            let operation = self.fetch_with_redirects(client, &request);
            let response = tokio::select! {
                _ = cancel.changed() => Err(WebFetchError::Cancelled),
                result = tokio::time::timeout(Duration::from_millis(timeout_ms), operation) => {
                    result.map_err(|_| WebFetchError::Timeout)?
                }
            }?;
            self.store(key, &response);
            Ok(response)
        })
    }
}

fn new_cache() -> Mutex<LruCache<String, CachedResponse>> {
    let capacity = NonZeroUsize::new(CACHE_CAPACITY).unwrap_or(NonZeroUsize::MIN);
    Mutex::new(LruCache::new(capacity))
}

fn cache_key(request: &WebFetchRequest) -> String {
    format!(
        "{}{sep}{}{sep}{}{sep}{}",
        request.url,
        request.max_bytes,
        request.max_chars,
        request.max_redirects,
        sep = CACHE_KEY_SEPARATOR
    )
}

fn redirect_target(
    response: &reqwest::Response,
    current: &reqwest::Url,
    redirects: u32,
    max_redirects: u32,
) -> Result<Option<reqwest::Url>, WebFetchError> {
    if !REDIRECT_STATUSES.contains(&response.status().as_u16()) {
        return Ok(None);
    }
    if redirects >= max_redirects {
        return Err(WebFetchError::RedirectBlocked(
            "超过最大重定向次数".to_owned(),
        ));
    }
    let location = response
        .headers()
        .get(LOCATION)
        .and_then(|value| value.to_str().ok())
        .ok_or_else(|| WebFetchError::RedirectBlocked("缺少 Location 响应头".to_owned()))?;
    let next = current
        .join(location)
        .map_err(|error| WebFetchError::InvalidUrl(error.to_string()))?;
    validate_public_url(next.as_str())?;
    Ok(Some(next))
}

async fn read_response(
    response: reqwest::Response,
    final_url: String,
    max_bytes: usize,
    max_chars: usize,
) -> Result<WebFetchResponse, WebFetchError> {
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = read_bounded_body(response, max_bytes)
        .await
        .map_err(map_body_error)?;
    let raw = String::from_utf8_lossy(&bytes);
    let rendered = render_body(&raw, content_type.as_deref())?;
    let (body, truncated) = truncate_chars(rendered, max_chars.max(1));
    Ok(WebFetchResponse {
        final_url,
        status,
        content_type,
        body,
        bytes: bytes.len(),
        truncated,
    })
}

fn render_body(raw: &str, content_type: Option<&str>) -> Result<String, WebFetchError> {
    let mime = content_type
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase());
    match mime.as_deref() {
        Some("text/html") | Some("application/xhtml+xml") => html_to_markdown(raw),
        Some(value) if value.starts_with("text/") => Ok(raw.to_owned()),
        Some("application/json")
        | Some("application/xml")
        | Some("application/javascript")
        | Some("application/markdown") => Ok(raw.to_owned()),
        None => Ok(raw.to_owned()),
        Some(other) => Err(WebFetchError::UnsupportedContentType(other.to_owned())),
    }
}

fn map_reqwest_error(error: reqwest::Error) -> WebFetchError {
    if error.is_timeout() {
        return WebFetchError::Timeout;
    }
    let message = error.to_string();
    if message.contains(BLOCKED_ADDRESS_MARKER) {
        return WebFetchError::BlockedAddress(message);
    }
    WebFetchError::Request(message)
}

fn map_body_error(error: BodyReadError) -> WebFetchError {
    match error {
        BodyReadError::TooLarge(limit) => WebFetchError::TooLarge { limit },
        BodyReadError::Transport(message) => WebFetchError::Request(message),
    }
}
