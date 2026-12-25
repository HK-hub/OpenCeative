//! Web Fetch/Search 契约测试：SSRF 防护、HTML 转换、预算、Brave 协议与工具输出。

mod common;

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

use common::mcp::{HttpMockServer, HttpRequestRecord, MockHttpResponse};
use common::temp_root;
use oc_core::harness::credentials::{CredentialError, CredentialProvider, SecretString};
use oc_core::harness::settings::{MAX_WEB_FETCH_REDIRECTS, MAX_WEB_FETCH_USER_AGENT_LENGTH};
use oc_core::harness::web::{
    BraveWebSearchBackend, ReqwestWebFetcher, WebFetchError, WebFetchRequest, WebFetchResponse,
    WebFetcher, WebFuture, WebSearchBackend, WebSearchError, WebSearchRequest, WebSearchResponse,
    WebSearchResult, is_public_ip, validate_public_url,
};
use oc_core::harness::{
    BuiltinToolDeps, HarnessSettings, InMemoryToolRegistry, NativeExecutionEnvironment,
    ToolContext, ToolError, ToolRegistry,
};
use serde_json::json;
use tokio::sync::watch;

fn public_fetch_request(url: &str) -> WebFetchRequest {
    WebFetchRequest {
        url: url.to_owned(),
        max_bytes: 1_000_000,
        max_chars: 100_000,
        timeout_ms: 5_000,
        max_redirects: 5,
        user_agent: "OpenCreative-Test".to_owned(),
    }
}

fn search_request(endpoint: String, max_results: usize) -> WebSearchRequest {
    WebSearchRequest {
        provider: "brave".to_owned(),
        query: "rust agent".to_owned(),
        max_results,
        endpoint,
        credential_ref: Some("credential:test/brave".to_owned()),
        timeout_ms: 5_000,
    }
}

fn server_addr(server: &HttpMockServer) -> SocketAddr {
    let url = reqwest::Url::parse(&server.endpoint()).expect("解析 mock endpoint");
    let port = url.port().expect("mock endpoint 端口");
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

fn test_client(host: &str, addr: SocketAddr) -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .resolve(host, addr)
        .build()
        .expect("创建测试 HTTP 客户端")
}

fn html_response() -> MockHttpResponse {
    MockHttpResponse {
        status: 200,
        content_type: Some("text/html; charset=utf-8".to_owned()),
        headers: Vec::new(),
        body: r#"<html><body><h1>标题</h1><p>内容 <a href="https://example.com">链接</a></p><ul><li>条目</li></ul></body></html>"#.to_owned(),
        delay_before_response_ms: 0,
    }
}

#[test]
fn public_ip_classification_blocks_private_and_reserved_ranges() {
    let blocked = [
        "127.0.0.1",
        "10.0.0.1",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.1",
        "0.0.0.0",
        "224.0.0.1",
        "::",
        "::1",
        "::127.0.0.1",
        "fc00::1",
        "fe80::1",
        "fec0::1",
        "100::1",
        "2001::1",
        "2001:2::1",
        "2001:10::1",
        "2001:db8::1",
        "::ffff:10.0.0.1",
        "64:ff9b::a00:1",
        "2002:a00:1::1",
    ];
    for address in blocked {
        assert!(
            !is_public_ip(address.parse().expect("IP 解析")),
            "{address} 应被判定为非公网地址"
        );
    }
    for address in [
        "8.8.8.8",
        "1.1.1.1",
        "2606:4700:4700::1111",
        "64:ff9b::808:808",
        "2002:808:808::1",
    ] {
        assert!(
            is_public_ip(address.parse().expect("IP 解析")),
            "{address} 应被判定为公网地址"
        );
    }
}

#[test]
fn url_validation_rejects_unsafe_inputs() {
    for invalid in [
        "ftp://example.com/file",
        "https://user:pass@example.com/",
        "http://localhost/",
        "http://service.internal/",
        "http://127.0.0.1/",
        "http://[::1]/",
        "http://[::ffff:127.0.0.1]/",
        "http://2130706433/",
        "http://0x7f000001/",
        "http://0177.0.0.1/",
        "http://localhost./",
    ] {
        assert!(validate_public_url(invalid).is_err(), "{invalid} 应被拒绝");
    }
    assert!(validate_public_url("https://example.com/docs").is_ok());
    let long_url = format!("https://example.com/{}", "a".repeat(3_000));
    assert!(validate_public_url(&long_url).is_err());
}

#[test]
fn web_settings_validate_redirect_and_user_agent_bounds() {
    let redirects = HarnessSettings {
        web_fetch_max_redirects: MAX_WEB_FETCH_REDIRECTS + 1,
        ..HarnessSettings::default()
    };
    assert!(redirects.validate().is_err());

    let user_agent = HarnessSettings {
        web_fetch_user_agent: "a".repeat(MAX_WEB_FETCH_USER_AGENT_LENGTH + 1),
        ..HarnessSettings::default()
    };
    assert!(user_agent.validate().is_err());

    let header_injection = HarnessSettings {
        web_fetch_user_agent: "Agent\r\nX-Injected: 1".to_owned(),
        ..HarnessSettings::default()
    };
    assert!(header_injection.validate().is_err());
}

#[tokio::test]
async fn reqwest_fetcher_converts_html_and_enforces_budgets() {
    let server = HttpMockServer::start(|_request| html_response()).await;
    let addr = server_addr(&server);
    let client = test_client("fetch.test", addr);
    let fetcher = ReqwestWebFetcher::with_client(client);
    let endpoint = format!("http://fetch.test:{}/mcp", addr.port());

    let response = fetcher
        .fetch(public_fetch_request(&endpoint), watch::channel(false).1)
        .await
        .expect("抓取应成功");
    assert_eq!(response.status, 200);
    assert!(response.body.contains("# 标题"));
    assert!(response.body.contains("[链接](https://example.com)"));
    assert!(!response.truncated);

    let mut small = public_fetch_request(&endpoint);
    small.max_bytes = 16;
    let too_large = fetcher
        .fetch(small, watch::channel(false).1)
        .await
        .expect_err("超过字节上限应失败");
    assert!(matches!(too_large, WebFetchError::TooLarge { .. }));

    let mut short = public_fetch_request(&endpoint);
    short.max_chars = 4;
    let truncated = fetcher
        .fetch(short, watch::channel(false).1)
        .await
        .expect("字符截断仍应返回结果");
    assert!(truncated.truncated);
    assert!(truncated.body.starts_with("# 标题"));
}

#[tokio::test]
async fn reqwest_fetcher_blocks_private_redirects_and_respects_limit() {
    let server = HttpMockServer::start(|_request| {
        MockHttpResponse::empty(302).with_header("Location", "http://127.0.0.1/secret")
    })
    .await;
    let addr = server_addr(&server);
    let fetcher = ReqwestWebFetcher::with_client(test_client("redirect.test", addr));
    let endpoint = format!("http://redirect.test:{}/mcp", addr.port());
    let error = fetcher
        .fetch(public_fetch_request(&endpoint), watch::channel(false).1)
        .await
        .expect_err("重定向到私网必须被阻止");
    assert!(matches!(error, WebFetchError::BlockedAddress(_)));

    let loop_server = HttpMockServer::start(|_request| {
        MockHttpResponse::empty(302).with_header("Location", "/loop")
    })
    .await;
    let loop_addr = server_addr(&loop_server);
    let fetcher = ReqwestWebFetcher::with_client(test_client("loop.test", loop_addr));
    let endpoint = format!("http://loop.test:{}/mcp", loop_addr.port());
    let mut request = public_fetch_request(&endpoint);
    request.max_redirects = 1;
    let error = fetcher
        .fetch(request, watch::channel(false).1)
        .await
        .expect_err("超过重定向上限必须失败");
    assert!(matches!(error, WebFetchError::RedirectBlocked(_)));

    let direct_private = fetcher
        .fetch(
            public_fetch_request("http://127.0.0.1/"),
            watch::channel(false).1,
        )
        .await
        .expect_err("私网 URL 必须被阻止");
    assert!(matches!(direct_private, WebFetchError::BlockedAddress(_)));
}

#[tokio::test]
async fn reqwest_fetcher_rejects_binary_content_and_honors_cancel() {
    let server = HttpMockServer::start(|_request| MockHttpResponse {
        status: 200,
        content_type: Some("application/pdf".to_owned()),
        headers: Vec::new(),
        body: "%PDF-1.7".to_owned(),
        delay_before_response_ms: 0,
    })
    .await;
    let addr = server_addr(&server);
    let fetcher = ReqwestWebFetcher::with_client(test_client("binary.test", addr));
    let endpoint = format!("http://binary.test:{}/mcp", addr.port());
    let error = fetcher
        .fetch(public_fetch_request(&endpoint), watch::channel(false).1)
        .await
        .expect_err("二进制响应应被拒绝");
    assert!(matches!(error, WebFetchError::UnsupportedContentType(_)));

    let cancelled = fetcher
        .fetch(public_fetch_request(&endpoint), watch::channel(true).1)
        .await
        .expect_err("已取消请求不应发起网络访问");
    assert!(matches!(cancelled, WebFetchError::Cancelled));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn reqwest_fetcher_times_out_slow_responses() {
    let server = HttpMockServer::start(|_request| html_response().with_delay_ms(200)).await;
    let addr = server_addr(&server);
    let fetcher = ReqwestWebFetcher::with_client(test_client("slow.test", addr));
    let mut request = public_fetch_request(&format!("http://slow.test:{}/mcp", addr.port()));
    request.timeout_ms = 20;
    let error = fetcher
        .fetch(request, watch::channel(false).1)
        .await
        .expect_err("慢响应应超时");
    assert!(matches!(error, WebFetchError::Timeout));
}

struct StaticCredentials;

impl CredentialProvider for StaticCredentials {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        if reference == "credential:test/brave" {
            Ok(SecretString::from("test-key"))
        } else {
            Err(CredentialError::NotFound(reference.to_owned()))
        }
    }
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
async fn brave_backend_maps_results_and_errors() {
    let server = HttpMockServer::start(brave_handler).await;
    let addr = server_addr(&server);
    let backend = BraveWebSearchBackend::with_client(
        Arc::new(StaticCredentials),
        test_client("search.test", addr),
    );
    let endpoint = format!("http://search.test:{}/mcp", addr.port());
    let response = backend
        .search(search_request(endpoint.clone(), 2), watch::channel(false).1)
        .await
        .expect("搜索应成功");
    assert_eq!(response.provider, "brave");
    assert_eq!(response.results.len(), 2);
    assert!(response.truncated);
    assert_eq!(response.results[0].source.as_deref(), Some("a.example"));

    let mut missing = search_request(endpoint.clone(), 2);
    missing.credential_ref = None;
    let error = backend
        .search(missing, watch::channel(false).1)
        .await
        .expect_err("缺少凭据引用应失败");
    assert!(matches!(error, WebSearchError::MissingCredential));

    let cancelled = backend
        .search(search_request(endpoint.clone(), 2), watch::channel(true).1)
        .await
        .expect_err("已取消搜索应直接返回");
    assert!(matches!(cancelled, WebSearchError::Cancelled));

    let mut wrong_provider = search_request(endpoint, 2);
    wrong_provider.provider = "unknown".to_owned();
    let error = backend
        .search(wrong_provider, watch::channel(false).1)
        .await
        .expect_err("未知 provider 应失败");
    assert!(matches!(error, WebSearchError::UnsupportedProvider(_)));
}

#[tokio::test]
async fn brave_backend_classifies_rate_limit_and_protocol_errors() {
    let limited = HttpMockServer::start(|_request| {
        MockHttpResponse::empty(429).with_header("Retry-After", "3")
    })
    .await;
    let addr = server_addr(&limited);
    let backend = BraveWebSearchBackend::with_client(
        Arc::new(StaticCredentials),
        test_client("limit.test", addr),
    );
    let error = backend
        .search(
            search_request(format!("http://limit.test:{}/mcp", addr.port()), 2),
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

    let invalid_json = HttpMockServer::start(|_request| MockHttpResponse {
        status: 200,
        content_type: Some("application/json".to_owned()),
        headers: Vec::new(),
        body: "not-json".to_owned(),
        delay_before_response_ms: 0,
    })
    .await;
    let addr = server_addr(&invalid_json);
    let backend = BraveWebSearchBackend::with_client(
        Arc::new(StaticCredentials),
        test_client("invalid.test", addr),
    );
    let error = backend
        .search(
            search_request(format!("http://invalid.test:{}/mcp", addr.port()), 2),
            watch::channel(false).1,
        )
        .await
        .expect_err("非法 JSON 应分类为协议错误");
    assert!(matches!(error, WebSearchError::Protocol(_)));
}

struct FakeFetcher;

impl WebFetcher for FakeFetcher {
    fn fetch(
        &self,
        request: WebFetchRequest,
        cancel: watch::Receiver<bool>,
    ) -> WebFuture<'_, Result<WebFetchResponse, WebFetchError>> {
        Box::pin(async move {
            assert!(!*cancel.borrow());
            Ok(WebFetchResponse {
                final_url: request.url,
                status: 200,
                content_type: Some("text/markdown".to_owned()),
                body: "# Fake".to_owned(),
                bytes: 6,
                truncated: false,
            })
        })
    }
}

struct FakeSearch;

impl WebSearchBackend for FakeSearch {
    fn search(
        &self,
        request: WebSearchRequest,
        _cancel: watch::Receiver<bool>,
    ) -> WebFuture<'_, Result<WebSearchResponse, WebSearchError>> {
        Box::pin(async move {
            Ok(WebSearchResponse {
                provider: request.provider,
                query: request.query,
                results: vec![WebSearchResult {
                    title: "Fake".to_owned(),
                    url: "https://example.com".to_owned(),
                    description: "desc".to_owned(),
                    source: Some("example.com".to_owned()),
                }],
                truncated: false,
            })
        })
    }
}

#[tokio::test]
async fn web_tools_use_injected_ports_and_format_untrusted_notice() {
    let root = temp_root("opencreative-web-tool-test");
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        web_fetcher: Arc::new(FakeFetcher),
        web_search: Arc::new(FakeSearch),
        ..BuiltinToolDeps::default()
    });
    assert_eq!(
        registry.get("web_fetch").expect("web_fetch 已注册").risk(),
        oc_protocol::ApprovalRisk::Medium
    );
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let context = ToolContext::new(
        &root,
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("创建工具上下文");
    let fetch = registry.get("web_fetch").expect("web_fetch 已注册");
    let output = fetch
        .execute(&context, json!({"url": "https://example.com/page"}))
        .await
        .expect("web_fetch 执行成功");
    assert!(output.content.contains("外部网页"));
    assert!(output.content.contains("# Fake"));
    assert!(!output.is_error);

    let search = registry.get("web_search").expect("web_search 已注册");
    let output = search
        .execute(&context, json!({"query": "rust", "max_results": 1}))
        .await
        .expect("web_search 执行成功");
    assert!(output.content.contains("https://example.com"));
    assert!(output.content.contains("外部网页"));

    let invalid = fetch
        .execute(&context, json!({"url": " "}))
        .await
        .expect_err("空 URL 应被拒绝");
    assert!(matches!(invalid, ToolError::InvalidArguments(_)));
}
