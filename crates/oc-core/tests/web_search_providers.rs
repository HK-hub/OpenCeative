//! Web 搜索 provider 契约测试：DDG HTML/Lite、Brave、Tavily、Exa 与错误分类。

mod common;

use std::sync::Arc;

use common::mcp::{HttpMockServer, HttpRequestRecord, MockHttpResponse};
use common::web_search::{
    StaticCredentials, endpoint, html_response, search_request, server_addr, test_client,
};
use oc_core::harness::web::{
    BraveSearchProvider, DuckDuckGoSearchProvider, ExaSearchProvider, TavilySearchProvider,
    WebSearchError, WebSearchProvider, WebSearchProviderId,
};
use serde_json::json;
use tokio::sync::watch;

#[tokio::test]
async fn duckduckgo_provider_parses_html_layout_and_redirects() {
    let html = r#"<html><body>
<div class="result"><h2><a class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Frust%3Fa%3D1&amp;rut=abc">Rust 语言</a></h2><a class="result__snippet">Rust 官网</a></div>
<div class="result"><h2><a class="result__a" href="https://docs.rs/">Docs.rs</a></h2><div class="result__snippet">Rust 文档</div></div>
</body></html>"#;
    let server = HttpMockServer::start(move |_request| html_response(200, html)).await;
    let addr = server_addr(&server);
    let provider = DuckDuckGoSearchProvider::with_client(test_client("ddg.test", addr));
    let url = endpoint("ddg.test", addr);
    let response = provider
        .search(
            search_request(WebSearchProviderId::DuckDuckGo, url.clone(), 2),
            watch::channel(false).1,
        )
        .await
        .expect("DDG HTML 解析应成功");
    assert_eq!(response.provider, "duckduckgo");
    assert_eq!(response.results.len(), 2);
    assert!(!response.truncated);
    assert_eq!(response.results[0].url, "https://example.com/rust?a=1");
    assert_eq!(response.results[0].title, "Rust 语言");
    assert_eq!(response.results[0].description, "Rust 官网");
    assert_eq!(response.results[0].source.as_deref(), Some("example.com"));

    let record = &server.requests()[0];
    assert_eq!(record.method, "GET");
    assert!(record.path.contains("q=rust+agent"));
    assert!(record.path.contains("kl=wt-wt"));
    assert_eq!(record.header("user-agent"), Some("OpenCreative-Test"));

    let truncated = provider
        .search(
            search_request(WebSearchProviderId::DuckDuckGo, url, 1),
            watch::channel(false).1,
        )
        .await
        .expect("结果截断应成功");
    assert_eq!(truncated.results.len(), 1);
    assert!(truncated.truncated);
}

#[tokio::test]
async fn duckduckgo_provider_parses_lite_layout() {
    let lite = r#"<table><tr><td><a class="result-link" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Flite.example%2F">Lite 结果</a></td></tr><tr><td class="result-snippet">Lite 摘要</td></tr></table>"#;
    let lite_server = HttpMockServer::start(move |_request| html_response(200, lite)).await;
    let lite_addr = server_addr(&lite_server);
    let lite_provider = DuckDuckGoSearchProvider::with_client(test_client("lite.test", lite_addr));
    let response = lite_provider
        .search(
            search_request(
                WebSearchProviderId::DuckDuckGo,
                endpoint("lite.test", lite_addr),
                5,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("DDG Lite 解析应成功");
    assert_eq!(response.results.len(), 1);
    assert_eq!(response.results[0].url, "https://lite.example/");
    assert_eq!(response.results[0].description, "Lite 摘要");
}

#[tokio::test]
async fn duckduckgo_provider_detects_rate_limits() {
    let server = HttpMockServer::start(|_request| html_response(202, "accepted")).await;
    let addr = server_addr(&server);
    let provider = DuckDuckGoSearchProvider::with_client(test_client("ddg202.test", addr));
    let error = provider
        .search(
            search_request(
                WebSearchProviderId::DuckDuckGo,
                endpoint("ddg202.test", addr),
                5,
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("HTTP 202 应识别为限流");
    assert!(matches!(error, WebSearchError::RateLimited { .. }));

    let anomaly = r#"<html><body><div class="anomaly-modal">Unfortunately, bots use DuckDuckGo too.</div></body></html>"#;
    let server = HttpMockServer::start(move |_request| html_response(200, anomaly)).await;
    let addr = server_addr(&server);
    let provider = DuckDuckGoSearchProvider::with_client(test_client("ddg-anomaly.test", addr));
    let error = provider
        .search(
            search_request(
                WebSearchProviderId::DuckDuckGo,
                endpoint("ddg-anomaly.test", addr),
                5,
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("anomaly 页面应识别为限流");
    assert!(matches!(error, WebSearchError::RateLimited { .. }));
}

fn brave_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    assert_eq!(request.method, "GET");
    assert_eq!(request.header("x-subscription-token"), Some("test-key"));
    assert!(request.path.starts_with("/mcp?"));
    assert!(request.path.contains("q=rust+agent"));
    assert!(request.path.contains("count=2"));
    MockHttpResponse::json(
        200,
        json!({
            "web": {
                "results": [
                    {"title": "A", "url": "https://a.example/one", "description": "desc A"},
                    {"title": "B", "url": "https://b.example/two", "description": "desc B"},
                    {"title": "C", "url": "https://c.example/three", "description": "desc C"}
                ]
            }
        }),
    )
}

#[tokio::test]
async fn brave_provider_maps_results_and_errors() {
    let server = HttpMockServer::start(brave_handler).await;
    let addr = server_addr(&server);
    let provider = BraveSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("search.test", addr),
    );
    let url = endpoint("search.test", addr);
    let response = provider
        .search(
            search_request(WebSearchProviderId::Brave, url.clone(), 2),
            watch::channel(false).1,
        )
        .await
        .expect("搜索应成功");
    assert_eq!(response.provider, "brave");
    assert_eq!(response.results.len(), 2);
    assert!(response.truncated);
    assert_eq!(response.results[0].source.as_deref(), Some("a.example"));

    let mut missing = search_request(WebSearchProviderId::Brave, url.clone(), 2);
    missing.credential_ref = None;
    let error = provider
        .search(missing, watch::channel(false).1)
        .await
        .expect_err("缺少凭据引用应失败");
    assert!(matches!(error, WebSearchError::MissingCredential));

    let cancelled = provider
        .search(
            search_request(WebSearchProviderId::Brave, url.clone(), 2),
            watch::channel(true).1,
        )
        .await
        .expect_err("已取消搜索应直接返回");
    assert!(matches!(cancelled, WebSearchError::Cancelled));

    let mut wrong_provider = search_request(WebSearchProviderId::Brave, url, 2);
    wrong_provider.provider = "unknown".to_owned();
    let error = provider
        .search(wrong_provider, watch::channel(false).1)
        .await
        .expect_err("未知 provider 应失败");
    assert!(matches!(error, WebSearchError::UnsupportedProvider(_)));
}

#[tokio::test]
async fn search_providers_classify_rate_limit_errors() {
    let limited = HttpMockServer::start(|_request| {
        MockHttpResponse::empty(429).with_header("Retry-After", "3")
    })
    .await;
    let addr = server_addr(&limited);
    let provider = BraveSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("limit.test", addr),
    );
    let error = provider
        .search(
            search_request(WebSearchProviderId::Brave, endpoint("limit.test", addr), 2),
            watch::channel(false).1,
        )
        .await
        .expect_err("429 应分类为限流");
    assert!(matches!(
        error,
        WebSearchError::RateLimited {
            retry_after_ms: Some(3_000)
        }
    ));
}

#[tokio::test]
async fn search_providers_classify_protocol_errors() {
    let invalid_json = HttpMockServer::start(|_request| MockHttpResponse {
        status: 200,
        content_type: Some("application/json".to_owned()),
        headers: Vec::new(),
        body: "not-json".to_owned(),
        delay_before_response_ms: 0,
    })
    .await;
    let addr = server_addr(&invalid_json);
    let provider = BraveSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("invalid.test", addr),
    );
    let error = provider
        .search(
            search_request(
                WebSearchProviderId::Brave,
                endpoint("invalid.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("非法 JSON 应分类为协议错误");
    assert!(matches!(error, WebSearchError::Protocol(_)));
}

#[tokio::test]
async fn search_providers_time_out_slow_responses() {
    let slow = HttpMockServer::start(|_request| {
        MockHttpResponse::json(200, json!({"web": {"results": []}})).with_delay_ms(200)
    })
    .await;
    let addr = server_addr(&slow);
    let provider = BraveSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("slow-search.test", addr),
    );
    let mut request = search_request(
        WebSearchProviderId::Brave,
        endpoint("slow-search.test", addr),
        2,
    );
    request.timeout_ms = 20;
    let error = provider
        .search(request, watch::channel(false).1)
        .await
        .expect_err("慢响应应超时");
    assert!(matches!(error, WebSearchError::Timeout));
}

fn tavily_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    assert_eq!(request.method, "POST");
    assert_eq!(request.header("authorization"), Some("Bearer test-key"));
    let body = request.body.as_ref().expect("Tavily JSON 请求体");
    assert_eq!(body["query"], "rust agent");
    assert_eq!(body["max_results"], 2);
    assert_eq!(body["search_depth"], "basic");
    assert_eq!(body["include_answer"], false);
    MockHttpResponse::json(
        200,
        json!({
            "results": [
                {"title": "T1", "url": "https://t1.example", "content": "content T1"},
                {"title": "T2", "url": "https://t2.example", "snippet": "snippet T2"}
            ]
        }),
    )
}

#[tokio::test]
async fn tavily_provider_posts_expected_payload_and_maps_results() {
    let server = HttpMockServer::start(tavily_handler).await;
    let addr = server_addr(&server);
    let provider = TavilySearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("tavily.test", addr),
    );
    let response = provider
        .search(
            search_request(
                WebSearchProviderId::Tavily,
                endpoint("tavily.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("Tavily 搜索应成功");
    assert_eq!(response.provider, "tavily");
    assert_eq!(response.results.len(), 2);
    assert_eq!(response.results[0].description, "content T1");
    assert_eq!(response.results[1].description, "snippet T2");
}

fn exa_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    assert_eq!(request.method, "POST");
    assert_eq!(request.header("x-api-key"), Some("test-key"));
    let body = request.body.as_ref().expect("Exa JSON 请求体");
    assert_eq!(body["query"], "rust agent");
    assert_eq!(body["numResults"], 2);
    assert_eq!(body["type"], "auto");
    assert_eq!(body["contents"]["highlights"], true);
    MockHttpResponse::json(
        200,
        json!({
            "results": [
                {
                    "title": "E1",
                    "url": "https://e1.example",
                    "highlights": ["h1", "h2", "h3", "h4"]
                },
                {"title": "E2", "url": "https://e2.example", "text": "fallback text"}
            ]
        }),
    )
}

#[tokio::test]
async fn exa_provider_requests_highlights_and_maps_results() {
    let server = HttpMockServer::start(exa_handler).await;
    let addr = server_addr(&server);
    let provider =
        ExaSearchProvider::with_client(Arc::new(StaticCredentials), test_client("exa.test", addr));
    let response = provider
        .search(
            search_request(WebSearchProviderId::Exa, endpoint("exa.test", addr), 2),
            watch::channel(false).1,
        )
        .await
        .expect("Exa 搜索应成功");
    assert_eq!(response.provider, "exa");
    assert_eq!(response.results[0].description, "h1 … h2 … h3");
    assert_eq!(response.results[1].description, "fallback text");
}
