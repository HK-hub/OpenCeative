//! MCP OAuth 设备码流程测试：本地 mock HTTP 服务验证发现、轮询与凭据持久化。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::transport::auth::CredentialStore;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use crate::harness::mcp::oauth_device::authorize_device_with_store;
use crate::harness::mcp::oauth_store::PersistentOAuthStore;
use crate::harness::mcp::{McpError, McpOAuthConfig, McpOAuthFlow};

fn response(status: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

async fn read_request(stream: &mut tokio::net::TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.expect("读取请求");
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        let text = String::from_utf8_lossy(&buffer);
        if let Some(end) = text.find("\r\n\r\n") {
            let headers = &text[..end];
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let lower = line.to_ascii_lowercase();
                    lower
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            if buffer.len() >= end + 4 + content_length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

#[tokio::test]
async fn device_flow_discovers_polls_and_persists_token() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("绑定 mock 端口");
    let port = listener.local_addr().expect("本地地址").port();
    let paths = Arc::new(Mutex::new(Vec::<String>::new()));
    let server_paths = Arc::clone(&paths);
    let server = tokio::spawn(async move {
        let metadata = format!(
            r#"{{"issuer":"http://127.0.0.1:{port}","authorization_endpoint":"http://127.0.0.1:{port}/authorize","token_endpoint":"http://127.0.0.1:{port}/token","device_authorization_endpoint":"http://127.0.0.1:{port}/device","response_types_supported":["code"]}}"#
        );
        let mut token_polls = 0;
        for _ in 0..4 {
            let (mut stream, _) = listener.accept().await.expect("accept");
            let request = read_request(&mut stream).await;
            let first_line = request.lines().next().unwrap_or_default().to_owned();
            let mut parts = first_line.split_whitespace();
            let method = parts.next().unwrap_or_default().to_owned();
            let path = parts.next().unwrap_or_default().to_owned();
            server_paths
                .lock()
                .expect("锁")
                .push(format!("{method} {path}"));
            let body = if method == "GET" && path.starts_with("/.well-known/") {
                response("200 OK", &metadata)
            } else if path == "/device" {
                response(
                    "200 OK",
                    &format!(
                        r#"{{"device_code":"dev-1","user_code":"ABCD-EFGH","verification_uri":"http://127.0.0.1:{port}/verify","verification_uri_complete":"http://127.0.0.1:{port}/verify?code=ABCD-EFGH","expires_in":60,"interval":1}}"#
                    ),
                )
            } else if path == "/token" {
                token_polls += 1;
                if token_polls == 1 {
                    response("400 Bad Request", r#"{"error":"authorization_pending"}"#)
                } else {
                    response(
                        "200 OK",
                        r#"{"access_token":"tok-1","token_type":"Bearer","expires_in":3600}"#,
                    )
                }
            } else {
                response("404 Not Found", r#"{"error":"not_found"}"#)
            };
            let _ = stream.write_all(body.as_bytes()).await;
        }
    });
    let store_path =
        std::env::temp_dir().join(format!("oc-mcp-oauth-{}.json", uuid::Uuid::new_v4()));
    let store = PersistentOAuthStore::at(store_path.clone());
    let oauth = McpOAuthConfig {
        flow: McpOAuthFlow::DeviceCode,
        client_id: "client-1".to_owned(),
        scopes: vec!["mcp:tools".to_owned()],
        device_poll_interval_ms: Some(100),
        callback_timeout_ms: Some(10_000),
        open_browser: false,
        ..McpOAuthConfig::default()
    };
    let server_url = format!("http://127.0.0.1:{port}/mcp");
    tokio::time::timeout(
        Duration::from_secs(5),
        authorize_device_with_store(&server_url, &oauth, &store),
    )
    .await
    .expect("设备授权超时")
    .expect("设备授权成功");
    server.await.expect("mock 服务结束");
    let stored = store.load().await.expect("读取凭据").expect("已持久化凭据");
    assert_eq!(stored.client_id, "client-1");
    assert!(stored.token_response.is_some(), "应保存访问令牌");
    let observed = paths.lock().expect("锁").clone();
    assert!(
        observed
            .iter()
            .any(|item| item == "GET /.well-known/oauth-authorization-server")
    );
    assert!(observed.iter().any(|item| item == "POST /device"));
    assert_eq!(
        observed
            .iter()
            .filter(|item| item.as_str() == "POST /token")
            .count(),
        2,
        "首次 pending、第二次成功"
    );
    let _ = std::fs::remove_file(store_path);
}

#[test]
fn device_code_config_requires_client_or_metadata_url() {
    let base = McpOAuthConfig {
        flow: McpOAuthFlow::DeviceCode,
        ..McpOAuthConfig::default()
    };
    let server = crate::harness::mcp::McpServerConfig {
        name: "device".to_owned(),
        enabled: true,
        transport: crate::harness::mcp::McpTransportConfig::StreamableHttp {
            url: "https://mcp.example.com/mcp".to_owned(),
            headers: Default::default(),
            credential_ref: None,
            credential_header: None,
            credential_prefix: None,
            oauth: Some(Box::new(base)),
        },
        handshake: Default::default(),
        request_timeout_ms: 10_000,
        client_capabilities: Default::default(),
    };
    assert!(matches!(server.validate(), Err(McpError::InvalidConfig(_))));
    let mut with_metadata = server.clone();
    if let crate::harness::mcp::McpTransportConfig::StreamableHttp { oauth, .. } =
        &mut with_metadata.transport
    {
        oauth.as_mut().expect("oauth").client_metadata_url =
            Some("https://client.example.com/metadata.json".to_owned());
    }
    assert!(with_metadata.validate().is_ok());
}
