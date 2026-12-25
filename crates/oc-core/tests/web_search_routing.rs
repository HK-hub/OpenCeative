//! Web 搜索路由与扩展 provider 契约测试：Firecrawl、Perplexity 与组合路由。

mod common;

use std::sync::Arc;

use common::mcp::{HttpMockServer, HttpRequestRecord, MockHttpResponse};
use common::web_search::{
    StaticCredentials, auto_search_request, endpoint, search_request, search_target, server_addr,
    test_client,
};
use oc_core::harness::web::{
    CompositeWebSearchBackend, FirecrawlSearchProvider, PerplexitySearchProvider, WebFuture,
    WebSearchAutoStrategy, WebSearchBackend, WebSearchError, WebSearchProvider,
    WebSearchProviderId, WebSearchRequest, WebSearchResponse,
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

struct FakeProvider {
    id: WebSearchProviderId,
    available: bool,
    fail: bool,
}

impl FakeProvider {
    fn healthy(id: WebSearchProviderId) -> Self {
        Self {
            id,
            available: true,
            fail: false,
        }
    }

    fn failing(id: WebSearchProviderId) -> Self {
        Self {
            id,
            available: true,
            fail: true,
        }
    }
}

impl WebSearchProvider for FakeProvider {
    fn id(&self) -> WebSearchProviderId {
        self.id
    }

    fn is_available(&self, _request: &WebSearchRequest) -> bool {
        self.available
    }

    fn search(
        &self,
        request: WebSearchRequest,
        _cancel: watch::Receiver<bool>,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        if self.fail {
            return Box::pin(async { Err(WebSearchError::Auth("mock auth failure".to_owned())) });
        }
        Box::pin(async move {
            Ok(WebSearchResponse {
                provider: self.id.as_str().to_owned(),
                query: request.query,
                results: Vec::new(),
                truncated: false,
            })
        })
    }
}

#[tokio::test]
async fn composite_backend_routes_and_reports_builtin_metadata() {
    let fake: Arc<dyn WebSearchProvider> =
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Tavily));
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

    let first: Arc<dyn WebSearchProvider> =
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Brave));
    let second: Arc<dyn WebSearchProvider> =
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Brave));
    let duplicate = CompositeWebSearchBackend::from_providers(vec![first, second]);
    assert!(matches!(
        duplicate,
        Err(WebSearchError::DuplicateProvider(_))
    ));

    assert_builtin_metadata();
}

fn assert_builtin_metadata() {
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

#[tokio::test]
async fn auto_ordered_falls_back_to_next_available_provider() {
    let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
        Arc::new(FakeProvider::failing(WebSearchProviderId::Brave)),
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Tavily)),
    ];
    let router = CompositeWebSearchBackend::from_providers(providers).expect("构造路由");
    let request = auto_search_request(
        WebSearchAutoStrategy::Ordered,
        vec![
            search_target(WebSearchProviderId::Brave),
            search_target(WebSearchProviderId::Tavily),
        ],
    );
    let response = router
        .search(request, watch::channel(false).1)
        .await
        .expect("第二个候选应成功");
    assert_eq!(response.provider, "tavily");
}

#[tokio::test]
async fn auto_round_robin_rotates_starting_provider() {
    let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Brave)),
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Tavily)),
    ];
    let router = CompositeWebSearchBackend::from_providers(providers).expect("构造路由");
    let targets = vec![
        search_target(WebSearchProviderId::Brave),
        search_target(WebSearchProviderId::Tavily),
    ];
    let first = router
        .search(
            auto_search_request(WebSearchAutoStrategy::RoundRobin, targets.clone()),
            watch::channel(false).1,
        )
        .await
        .expect("第一次轮询");
    let second = router
        .search(
            auto_search_request(WebSearchAutoStrategy::RoundRobin, targets),
            watch::channel(false).1,
        )
        .await
        .expect("第二次轮询");
    assert_eq!(first.provider, "brave");
    assert_eq!(second.provider, "tavily");
}

#[tokio::test]
async fn auto_random_skips_unavailable_and_reports_no_provider() {
    let unavailable = FakeProvider {
        id: WebSearchProviderId::Brave,
        available: false,
        fail: false,
    };
    let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
        Arc::new(unavailable),
        Arc::new(FakeProvider::healthy(WebSearchProviderId::Tavily)),
    ];
    let router = CompositeWebSearchBackend::from_providers(providers).expect("构造路由");
    let targets = vec![
        search_target(WebSearchProviderId::Brave),
        search_target(WebSearchProviderId::Tavily),
    ];
    for _ in 0..4 {
        let response = router
            .search(
                auto_search_request(WebSearchAutoStrategy::Random, targets.clone()),
                watch::channel(false).1,
            )
            .await
            .expect("random 应只选择可用 provider");
        assert_eq!(response.provider, "tavily");
    }

    let unavailable_only: Arc<dyn WebSearchProvider> = Arc::new(FakeProvider {
        id: WebSearchProviderId::Brave,
        available: false,
        fail: false,
    });
    let empty =
        CompositeWebSearchBackend::from_providers(vec![unavailable_only]).expect("构造空路由");
    let error = empty
        .search(
            auto_search_request(
                WebSearchAutoStrategy::Ordered,
                vec![search_target(WebSearchProviderId::Brave)],
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("无可用 provider 应失败");
    assert!(matches!(error, WebSearchError::NoAvailableProvider));
}

#[tokio::test]
async fn auto_all_failed_returns_aggregated_error() {
    let providers: Vec<Arc<dyn WebSearchProvider>> = vec![
        Arc::new(FakeProvider::failing(WebSearchProviderId::Brave)),
        Arc::new(FakeProvider::failing(WebSearchProviderId::Tavily)),
    ];
    let router = CompositeWebSearchBackend::from_providers(providers).expect("构造路由");
    let error = router
        .search(
            auto_search_request(
                WebSearchAutoStrategy::Ordered,
                vec![
                    search_target(WebSearchProviderId::Brave),
                    search_target(WebSearchProviderId::Tavily),
                ],
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("全部失败应聚合错误");
    assert!(matches!(
        error,
        WebSearchError::AllProvidersFailed { details }
            if details.contains("brave") && details.contains("tavily")
    ));

    let single: Arc<dyn WebSearchProvider> =
        Arc::new(FakeProvider::failing(WebSearchProviderId::Brave));
    let single_router = CompositeWebSearchBackend::from_providers(vec![single]).expect("构造路由");
    let error = single_router
        .search(
            auto_search_request(
                WebSearchAutoStrategy::Ordered,
                vec![search_target(WebSearchProviderId::Brave)],
            ),
            watch::channel(false).1,
        )
        .await
        .expect_err("单候选失败应保留原始错误");
    assert!(matches!(error, WebSearchError::Auth(_)));
}

#[tokio::test]
async fn builtin_router_executes_tavily_through_shared_pipeline() {
    let server = HttpMockServer::start(|request| {
        assert_eq!(request.header("authorization"), Some("Bearer test-key"));
        MockHttpResponse::json(
            200,
            json!({"results": [
                {"title": "Tavily Result", "url": "https://t.example", "content": "snippet"}
            ]}),
        )
    })
    .await;
    let addr = server_addr(&server);
    let router = CompositeWebSearchBackend::builtin_with_client(
        Arc::new(StaticCredentials),
        test_client("tavily.test", addr),
    );
    let response = router
        .search(
            search_request(
                WebSearchProviderId::Tavily,
                endpoint("tavily.test", addr),
                2,
            ),
            watch::channel(false).1,
        )
        .await
        .expect("Tavily 应通过内置路由成功执行");
    assert_eq!(response.provider, "tavily");
    assert_eq!(response.results[0].title, "Tavily Result");
}
