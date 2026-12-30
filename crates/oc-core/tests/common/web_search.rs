//! Web 搜索 provider 测试共享夹具：凭据、请求、mock endpoint 与 HTML 响应。

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use oc_core::harness::credentials::{CredentialError, CredentialProvider, SecretString};
use oc_core::harness::web::{
    WebSearchAutoRequest, WebSearchAutoStrategy, WebSearchProviderId, WebSearchRequest,
    WebSearchTarget,
};

use super::mcp::{HttpMockServer, MockHttpResponse};

/// 解析测试凭据引用 `credential:test/key` 的静态提供者。
pub struct StaticCredentials;

impl CredentialProvider for StaticCredentials {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        if reference == "credential:test/key" {
            Ok(SecretString::from("test-key"))
        } else {
            Err(CredentialError::NotFound(reference.to_owned()))
        }
    }
}

/// 构造测试搜索请求；带密钥 provider 自动附带 `credential:test/key`。
pub fn search_request(
    provider: WebSearchProviderId,
    endpoint: String,
    max_results: usize,
) -> WebSearchRequest {
    WebSearchRequest {
        provider: provider.as_str().to_owned(),
        query: "rust agent".to_owned(),
        max_results,
        endpoint,
        credential_ref: provider
            .requires_credential()
            .then(|| "credential:test/key".to_owned()),
        timeout_ms: 5_000,
        user_agent: "OpenCreative-Test".to_owned(),
        auto: None,
    }
}

/// 构造 auto 模式搜索请求。
pub fn auto_search_request(
    strategy: WebSearchAutoStrategy,
    targets: Vec<WebSearchTarget>,
) -> WebSearchRequest {
    WebSearchRequest {
        provider: "auto".to_owned(),
        query: "rust agent".to_owned(),
        max_results: 2,
        endpoint: String::new(),
        credential_ref: None,
        timeout_ms: 5_000,
        user_agent: "OpenCreative-Test".to_owned(),
        auto: Some(WebSearchAutoRequest {
            strategy,
            targets,
            cooldown_ms: 0,
            max_retries: 0,
        }),
    }
}

/// 构造 auto 模式候选目标。
pub fn search_target(provider: WebSearchProviderId) -> WebSearchTarget {
    WebSearchTarget {
        provider: provider.as_str().to_owned(),
        endpoint: format!("https://{}.example/search", provider.as_str()),
        credential_ref: provider
            .requires_credential()
            .then(|| "credential:test/key".to_owned()),
    }
}

/// 读取 mock server 的本地监听地址。
pub fn server_addr(server: &HttpMockServer) -> SocketAddr {
    let url = reqwest::Url::parse(&server.endpoint()).expect("解析 mock endpoint");
    let port = url.port().expect("mock endpoint 端口");
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port)
}

/// 创建仅允许访问本地 mock 的测试 HTTP 客户端。
pub fn test_client(host: &str, addr: SocketAddr) -> reqwest::Client {
    reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .resolve(host, addr)
        .build()
        .expect("创建测试 HTTP 客户端")
}

/// 生成 mock provider endpoint。
pub fn endpoint(host: &str, addr: SocketAddr) -> String {
    format!("http://{host}:{}/mcp", addr.port())
}

/// 构造 HTML 响应。
pub fn html_response(status: u16, body: &str) -> MockHttpResponse {
    MockHttpResponse {
        status,
        content_type: Some("text/html; charset=utf-8".to_owned()),
        headers: Vec::new(),
        body: body.to_owned(),
        delay_before_response_ms: 0,
    }
}
