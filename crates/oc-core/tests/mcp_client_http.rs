//! MCP Streamable HTTP 集成测试：现代无状态、legacy 会话与凭据注入。

mod common;

use std::sync::Arc;

use common::mcp::{HttpMockServer, cancel_channel, http_config};
use common::mcp_handlers::{
    CREDENTIAL_REF, DEPLOY_TOOL, ECHO_TOOL, HTTP_LEGACY_SERVER_NAME, HTTP_LEGACY_VERSION,
    HTTP_MODERN_SERVER_NAME, LEGACY_SESSION_ID, MissingCredentialProvider, REGION_HEADER_VALUE,
    REGION_VALUE, StaticCredentialProvider, http_legacy_handler, http_modern_handler,
};
use oc_core::harness::mcp::STATELESS_PROTOCOL_VERSION;
use oc_core::harness::{
    DefaultMcpClientManager, InMemoryToolRegistry, McpClientManager, McpError, McpHandshakeMode,
    McpProtocolEra, McpTransportConfig, RmcpSessionFactory, register_mcp_tools,
};
use serde_json::json;

#[tokio::test]
async fn streamable_http_modern_uses_stateless_headers_and_bearer_credential() {
    let server = HttpMockServer::start(http_modern_handler).await;
    let mut config = http_config(
        HTTP_MODERN_SERVER_NAME,
        server.endpoint(),
        McpHandshakeMode::Auto,
        Some(CREDENTIAL_REF),
    );
    if let McpTransportConfig::StreamableHttp { headers, .. } = &mut config.transport {
        headers.insert("X-Custom-Trace".to_owned(), "trace-123".to_owned());
    }
    let manager = Arc::new(
        DefaultMcpClientManager::new(
            vec![config],
            Arc::new(RmcpSessionFactory::new(
                Arc::new(StaticCredentialProvider),
                "opencreative-http-test",
                common::mcp::TEST_CLIENT_VERSION,
            )),
        )
        .expect("管理器配置合法"),
    );

    let registry = InMemoryToolRegistry::new();
    let registered = register_mcp_tools(
        &registry,
        Arc::clone(&manager) as Arc<dyn McpClientManager>,
        &[HTTP_MODERN_SERVER_NAME.to_owned()],
    )
    .await
    .expect("注册 HTTP MCP 工具应成功");
    assert_eq!(
        registered,
        vec![format!("mcp__{HTTP_MODERN_SERVER_NAME}__{DEPLOY_TOOL}")]
    );

    let info = manager
        .connection_info(HTTP_MODERN_SERVER_NAME)
        .await
        .expect("管理器应保留连接信息");
    assert_eq!(info.era, McpProtocolEra::Stateless2026);
    assert_eq!(info.protocol_version, STATELESS_PROTOCOL_VERSION);
    assert_eq!(info.server_info["name"], "mock-modern");

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let result = manager
        .call_tool(
            HTTP_MODERN_SERVER_NAME,
            DEPLOY_TOOL,
            json!({"region": REGION_VALUE}),
            cancel_rx,
        )
        .await
        .expect("HTTP 工具调用应完成");
    assert_eq!(result.content, format!("deployed:{REGION_VALUE}"));
    assert!(!result.is_error);

    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path == "/mcp"),
        "所有请求都应发往 /mcp 端点"
    );
    let posts = server.requests_by_method("POST");
    let discover = posts
        .iter()
        .find(|request| request.rpc_method() == Some("server/discover"))
        .expect("应发送 server/discover");
    assert_eq!(
        discover.header("mcp-protocol-version"),
        Some(STATELESS_PROTOCOL_VERSION)
    );
    assert_eq!(discover.header("mcp-method"), Some("server/discover"));
    assert_eq!(
        discover.header("authorization"),
        Some("Bearer secret-token")
    );
    assert_eq!(discover.header("x-custom-trace"), Some("trace-123"));
    assert_eq!(discover.header("mcp-session-id"), None);

    let list = posts
        .iter()
        .find(|request| request.rpc_method() == Some("tools/list"))
        .expect("应发送 tools/list");
    assert_eq!(list.header("mcp-method"), Some("tools/list"));
    assert_eq!(
        list.header("mcp-protocol-version"),
        Some(STATELESS_PROTOCOL_VERSION)
    );
    assert_eq!(list.header("authorization"), Some("Bearer secret-token"));
    assert_eq!(list.header("x-custom-trace"), Some("trace-123"));
    assert_eq!(list.header("mcp-session-id"), None);

    let call = posts
        .iter()
        .find(|request| request.rpc_method() == Some("tools/call"))
        .expect("应发送 tools/call");
    assert_eq!(call.header("mcp-method"), Some("tools/call"));
    assert_eq!(call.header("mcp-name"), Some(DEPLOY_TOOL));
    assert_eq!(call.header("mcp-param-region"), Some(REGION_HEADER_VALUE));
    assert_eq!(
        call.header("mcp-protocol-version"),
        Some(STATELESS_PROTOCOL_VERSION)
    );
    assert_eq!(call.header("mcp-session-id"), None);
    assert!(
        server.requests_by_method("GET").is_empty(),
        "现代协议不建立 GET SSE 流"
    );

    manager.close_server(HTTP_MODERN_SERVER_NAME).await;
    assert!(
        server.requests_by_method("DELETE").is_empty(),
        "现代协议无会话，不应发送 DELETE"
    );
}

#[tokio::test]
async fn streamable_http_legacy_keeps_session_and_cleans_up_on_close() {
    let server = HttpMockServer::start(http_legacy_handler).await;
    let config = http_config(
        HTTP_LEGACY_SERVER_NAME,
        server.endpoint(),
        McpHandshakeMode::Legacy,
        Some(CREDENTIAL_REF),
    );
    let manager = Arc::new(
        DefaultMcpClientManager::new(
            vec![config],
            Arc::new(RmcpSessionFactory::new(
                Arc::new(StaticCredentialProvider),
                "opencreative-http-legacy-test",
                common::mcp::TEST_CLIENT_VERSION,
            )),
        )
        .expect("管理器配置合法"),
    );

    let tools = manager
        .list_tools(HTTP_LEGACY_SERVER_NAME)
        .await
        .expect("legacy HTTP 工具发现应成功");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, ECHO_TOOL);

    let info = manager
        .connection_info(HTTP_LEGACY_SERVER_NAME)
        .await
        .expect("管理器应保留连接信息");
    assert_eq!(info.era, McpProtocolEra::Legacy);
    assert_eq!(info.protocol_version, HTTP_LEGACY_VERSION);

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let result = manager
        .call_tool(
            HTTP_LEGACY_SERVER_NAME,
            ECHO_TOOL,
            json!({"text": "hi-http"}),
            cancel_rx,
        )
        .await
        .expect("legacy HTTP 调用应成功");
    assert_eq!(result.content, "http-echo:hi-http");
    assert!(!result.is_error);

    assert!(
        server
            .requests()
            .iter()
            .all(|request| request.path == "/mcp"),
        "所有请求都应发往 /mcp 端点"
    );
    let posts = server.requests_by_method("POST");
    let initialize = posts
        .iter()
        .find(|request| request.rpc_method() == Some("initialize"))
        .expect("应发送 initialize");
    assert_eq!(initialize.header("mcp-session-id"), None);
    assert_eq!(initialize.header("mcp-method"), None);
    assert_eq!(
        initialize.header("authorization"),
        Some("Bearer secret-token")
    );

    let initialized = posts
        .iter()
        .find(|request| request.rpc_method() == Some("notifications/initialized"))
        .expect("应发送 notifications/initialized");
    assert_eq!(
        initialized.header("mcp-session-id"),
        Some(LEGACY_SESSION_ID)
    );
    assert_eq!(
        initialized.header("mcp-protocol-version"),
        Some(HTTP_LEGACY_VERSION)
    );

    let list = posts
        .iter()
        .find(|request| request.rpc_method() == Some("tools/list"))
        .expect("应发送 tools/list");
    assert_eq!(list.header("mcp-session-id"), Some(LEGACY_SESSION_ID));
    assert_eq!(
        list.header("mcp-protocol-version"),
        Some(HTTP_LEGACY_VERSION)
    );
    assert_eq!(list.header("mcp-method"), None);

    let call = posts
        .iter()
        .find(|request| request.rpc_method() == Some("tools/call"))
        .expect("应发送 tools/call");
    assert_eq!(call.header("mcp-session-id"), Some(LEGACY_SESSION_ID));
    assert_eq!(call.header("mcp-method"), None);

    let get = server.wait_for(|request| request.method == "GET").await;
    assert_eq!(
        get.header("mcp-session-id"),
        Some(LEGACY_SESSION_ID),
        "legacy HTTP 应以会话 ID 打开 GET SSE 流"
    );

    manager.close_server(HTTP_LEGACY_SERVER_NAME).await;
    let deletes = server.requests_by_method("DELETE");
    assert_eq!(deletes.len(), 1, "关闭会话应发送 DELETE");
    assert_eq!(deletes[0].header("mcp-session-id"), Some(LEGACY_SESSION_ID));
    assert_eq!(
        deletes[0].header("authorization"),
        Some("Bearer secret-token")
    );
}

#[tokio::test]
async fn http_credential_resolution_failure_maps_to_auth_error() {
    let server = HttpMockServer::start(http_modern_handler).await;
    let config = http_config(
        HTTP_MODERN_SERVER_NAME,
        server.endpoint(),
        McpHandshakeMode::Auto,
        Some(CREDENTIAL_REF),
    );
    let manager = DefaultMcpClientManager::new(
        vec![config],
        Arc::new(RmcpSessionFactory::new(
            Arc::new(MissingCredentialProvider),
            "opencreative-auth-test",
            common::mcp::TEST_CLIENT_VERSION,
        )),
    )
    .expect("管理器配置合法");

    let error = manager
        .list_tools(HTTP_MODERN_SERVER_NAME)
        .await
        .expect_err("凭据缺失应失败");
    assert!(matches!(error, McpError::Auth(_)), "实际错误：{error:?}");
    assert!(
        server.requests().is_empty(),
        "凭据解析失败不应发出 HTTP 请求"
    );
}
