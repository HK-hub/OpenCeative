//! Web 搜索路由与扩展 provider 契约测试：Firecrawl、Perplexity 与组合路由。

mod common;

use std::sync::Arc;

use common::mcp::{HttpMockServer, HttpRequestRecord, MockHttpResponse};
use common::web_search::{StaticCredentials, endpoint, search_request, server_addr, test_client};
use oc_core::harness::web::{
    CompositeWebSearchBackend, FirecrawlSearchProvider, PerplexitySearchProvider, WebFuture,
    WebSearchBackend, WebSearchError, WebSearchProvider, WebSearchProviderId, WebSearchRequest,
    WebSearchResponse,
};
use serde_json::json;
use tokio::sync::watch;

fn firecrawl_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    assert_eq!(request.method, "POST");
    assert_eq!(request.header("authorization"), Some("Bearer test-key"));
    let body = request.body.as_ref().expect("Firecrawl JSON 请求体");
    assert_eq!(body["query"], "rust agent");
    assert_eq!(body["limit"], 2);
    MockHttpResponse::json(
        200,
        json!({
            "success": true,
            "data": {
                "web": [
                    {"title": "F1", "url": "https://f1.example", "description": "desc F1"}
                ]
            }
        }),
    )
}

#[tokio::test]
async fn firecrawl_provider_handles_envelope_and_failure() {
    let server = HttpMockServer::start(firecrawl_handler).await;
    let addr = server_addr(&server);
    let provider = FirecrawlSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("firecrawl.test", addr),
    );
    let response = provider
        .search(
            search_request(
                WebSearchProviderId::Firecrawl,
                endpoint("firecrawl.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("Firecrawl 搜索应成功");
    assert_eq!(response.results.len(), 1);
    assert_eq!(response.results[0].description, "desc F1");

    let failed = HttpMockServer::start(|_request| {
        MockHttpResponse::json(200, json!({"success": false, "error": "bad key"}))
    })
    .await;
    let addr = server_addr(&failed);
    let provider = FirecrawlSearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("firecrawl-fail.test", addr),
    );
    let error = provider
        .search(
            search_request(
                WebSearchProviderId::Firecrawl,
                endpoint("firecrawl-fail.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("success=false 应失败");
    assert!(matches!(
        error,
        WebSearchError::Protocol(message) if message.contains("bad key")
    ));
}

fn perplexity_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    assert_eq!(request.method, "POST");
    assert_eq!(request.header("authorization"), Some("Bearer test-key"));
    let body = request.body.as_ref().expect("Perplexity JSON 请求体");
    assert_eq!(body["query"], "rust agent");
    assert_eq!(body["max_results"], 2);
    MockHttpResponse::json(
        200,
        json!({
            "results": [
                {"title": "P1", "url": "https://p1.example", "snippet": "snippet P1"},
                {"title": "P2", "url": "https://p2.example", "snippet": "snippet P2"}
            ]
        }),
    )
}

#[tokio::test]
async fn perplexity_provider_posts_expected_payload_and_maps_snippets() {
    let server = HttpMockServer::start(perplexity_handler).await;
    let addr = server_addr(&server);
    let provider = PerplexitySearchProvider::with_client(
        Arc::new(StaticCredentials),
        test_client("perplexity.test", addr),
    );
    let response = provider
        .search(
            search_request(
                WebSearchProviderId::Perplexity,
                endpoint("perplexity.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("Perplexity 搜索应成功");
    assert_eq!(response.results.len(), 2);
    assert_eq!(response.results[0].description, "snippet P1");
}

struct FakeProvider(WebSearchProviderId);

impl WebSearchProvider for FakeProvider {
    fn id(&self) -> WebSearchProviderId {
        self.0
    }

    fn search(
        &self,
        request: WebSearchRequest,
        _cancel: watch::Receiver<bool>,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            Ok(WebSearchResponse {
                provider: self.0.as_str().to_owned(),
                query: request.query,
                results: Vec::new(),
                truncated: false,
            })
        })
    }
}

#[tokio::test]
async fn composite_backend_routes_and_reports_builtin_metadata() {
    let fake: Arc<dyn WebSearchProvider> = Arc::new(FakeProvider(WebSearchProviderId::Tavily));
    let router = CompositeWebSearchBackend::from_providers(vec![fake]).expect("构造路由");
    let response = router
        .search(
            search_request(
                WebSearchProviderId::Tavily,
                "https://tavily.example/search".to_owned(),
                1,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("已注册 provider 应路由成功");
    assert_eq!(response.provider, "tavily");

    let error = router
        .search(
            search_request(
                WebSearchProviderId::Brave,
                "https://brave.example/search".to_owned(),
                1,
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("未注册 provider 应失败");
    assert!(matches!(error, WebSearchError::UnsupportedProvider(_)));

    let first: Arc<dyn WebSearchProvider> = Arc::new(FakeProvider(WebSearchProviderId::Brave));
    let second: Arc<dyn WebSearchProvider> = Arc::new(FakeProvider(WebSearchProviderId::Brave));
    let duplicate = CompositeWebSearchBackend::from_providers(vec![first, second]);
    assert!(matches!(
        duplicate,
        Err(WebSearchError::DuplicateProvider(_))
    ));

    let providers = CompositeWebSearchBackend::builtin().providers();
    assert_eq!(providers.len(), WebSearchProviderId::ALL.len());
    assert_eq!(providers[0].id, WebSearchProviderId::DuckDuckGo);
    assert!(!providers[0].requires_credential);
    let brave = providers
        .iter()
        .find(|info| info.id == WebSearchProviderId::Brave)
        .expect("应包含 Brave");
    assert!(brave.requires_credential);
    assert_eq!(brave.credential_env, Some("BRAVE_API_KEY"));
}
