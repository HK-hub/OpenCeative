//! DuckDuckGo HTML/Lite provider：免密钥搜索，复用 `scraper` 解析结果并识别限流页。

use reqwest::Client;
use reqwest::Url;
use reqwest::header::{ACCEPT, USER_AGENT};
use scraper::{ElementRef, Html, Selector};

use crate::harness::execution::CancelToken;

use super::super::body::read_bounded_body;
use super::super::types::{WebFuture, WebSearchError, WebSearchRequest, WebSearchResponse};
use super::common::{
    MAX_SEARCH_RESPONSE_BYTES, classify_error_response, execute_budgeted, finalize_results,
    map_body_error, map_reqwest_error, normalize_result, parse_endpoint, retry_after_ms,
    search_future, validate_request,
};
use super::http::SearchHttp;
use super::ids::WebSearchProviderId;
use super::provider::WebSearchProvider;

const ACCEPT_VALUE: &str = "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8";
const WORLDWIDE_REGION: &str = "wt-wt";
const ANOMALY_MARKERS: [&str; 3] = [
    "anomaly-modal",
    "anomaly.js",
    "unfortunately, bots use duckduckgo too",
];
const HTML_RESULT_CONTAINER: &str = "div.result";
const HTML_RESULT_LINK: &str = "a.result__a";
const HTML_SNIPPET: &str = ".result__snippet";
const LITE_RESULT_LINK: &str = "a.result-link";
const LITE_SNIPPET: &str = "td.result-snippet";

/// DuckDuckGo HTML/Lite 搜索 provider。
pub struct DuckDuckGoSearchProvider {
    http: SearchHttp,
}

impl Default for DuckDuckGoSearchProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl DuckDuckGoSearchProvider {
    /// 使用默认安全客户端创建 provider。
    pub fn new() -> Self {
        Self {
            http: SearchHttp::builtin(),
        }
    }

    /// 使用外部 HTTP 客户端（测试或显式代理场景）创建 provider。
    pub fn with_client(client: Client) -> Self {
        Self {
            http: SearchHttp::from_client(client),
        }
    }

    pub(super) fn with_http(http: SearchHttp) -> Self {
        Self { http }
    }

    async fn run(&self, request: WebSearchRequest) -> Result<WebSearchResponse, WebSearchError> {
        validate_request(&request, WebSearchProviderId::DuckDuckGo)?;
        if request.user_agent.trim().is_empty() {
            return Err(WebSearchError::InvalidRequest(
                "user_agent 不能为空".to_owned(),
            ));
        }
        let mut url = parse_endpoint(&request.endpoint)?;
        url.query_pairs_mut()
            .append_pair("q", &request.query)
            .append_pair("kl", WORLDWIDE_REGION);
        let response = self
            .http
            .client()?
            .get(url)
            .header(ACCEPT, ACCEPT_VALUE)
            .header(USER_AGENT, &request.user_agent)
            .send()
            .await
            .map_err(map_reqwest_error)?;
        if response.status().as_u16() == 202 {
            return Err(WebSearchError::RateLimited {
                retry_after_ms: retry_after_ms(&response),
            });
        }
        if !response.status().is_success() {
            return Err(classify_error_response(response).await);
        }
        let bytes = read_bounded_body(response, MAX_SEARCH_RESPONSE_BYTES)
            .await
            .map_err(map_body_error)?;
        let html = String::from_utf8_lossy(&bytes);
        let lower = html.to_ascii_lowercase();
        if ANOMALY_MARKERS.iter().any(|marker| lower.contains(marker)) {
            return Err(WebSearchError::RateLimited {
                retry_after_ms: None,
            });
        }
        let results = parse_results(&html)?;
        Ok(finalize_results(
            WebSearchProviderId::DuckDuckGo,
            request.query,
            results,
            request.max_results,
        ))
    }
}

impl WebSearchProvider for DuckDuckGoSearchProvider {
    fn id(&self) -> WebSearchProviderId {
        WebSearchProviderId::DuckDuckGo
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

fn parse_results(html: &str) -> Result<Vec<super::super::types::WebSearchResult>, WebSearchError> {
    let document = Html::parse_document(html);
    let html_links = selector(HTML_RESULT_LINK)?;
    if document.select(&html_links).next().is_some() {
        parse_html_layout(&document)
    } else {
        parse_lite_layout(&document)
    }
}

fn parse_html_layout(
    document: &Html,
) -> Result<Vec<super::super::types::WebSearchResult>, WebSearchError> {
    let containers = selector(HTML_RESULT_CONTAINER)?;
    let links = selector(HTML_RESULT_LINK)?;
    let snippets = selector(HTML_SNIPPET)?;
    let mut results = Vec::new();
    for container in document.select(&containers) {
        let Some(link) = container.select(&links).next() else {
            continue;
        };
        let title = element_text(&link);
        let url = clean_duckduckgo_url(link.value().attr("href").unwrap_or_default());
        let description = container
            .select(&snippets)
            .next()
            .map(|element| element_text(&element))
            .unwrap_or_default();
        if let Some(result) = normalize_result(Some(&title), &url, Some(&description)) {
            results.push(result);
        }
    }
    Ok(results)
}

fn parse_lite_layout(
    document: &Html,
) -> Result<Vec<super::super::types::WebSearchResult>, WebSearchError> {
    let links = selector(LITE_RESULT_LINK)?;
    let snippet_selector = selector(LITE_SNIPPET)?;
    let snippets: Vec<String> = document
        .select(&snippet_selector)
        .map(|element| element_text(&element))
        .collect();
    let mut results = Vec::new();
    for (index, link) in document.select(&links).enumerate() {
        let title = element_text(&link);
        let url = clean_duckduckgo_url(link.value().attr("href").unwrap_or_default());
        let description = snippets.get(index).map(String::as_str).unwrap_or_default();
        if let Some(result) = normalize_result(Some(&title), &url, Some(description)) {
            results.push(result);
        }
    }
    Ok(results)
}

fn selector(raw: &str) -> Result<Selector, WebSearchError> {
    Selector::parse(raw)
        .map_err(|error| WebSearchError::Protocol(format!("DDG 选择器无效：{error}")))
}

fn element_text(element: &ElementRef<'_>) -> String {
    let raw: String = element.text().collect();
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn clean_duckduckgo_url(raw: &str) -> String {
    let raw = raw.trim();
    if raw.is_empty() {
        return String::new();
    }
    let normalized = if raw.starts_with("//") {
        format!("https:{raw}")
    } else if raw.starts_with('/') {
        format!("https://duckduckgo.com{raw}")
    } else {
        raw.to_owned()
    };
    let Ok(url) = Url::parse(&normalized) else {
        return raw.to_owned();
    };
    if let Some(host) = url.host_str() {
        let is_duckduckgo =
            host.eq_ignore_ascii_case("duckduckgo.com") || host.ends_with(".duckduckgo.com");
        if is_duckduckgo {
            if let Some((_, target)) = url.query_pairs().find(|(key, _)| key == "uddg") {
                return target.into_owned();
            }
            if url.path().starts_with("/y.js") {
                return String::new();
            }
        }
    }
    if raw.starts_with("//") {
        normalized
    } else {
        raw.to_owned()
    }
}
