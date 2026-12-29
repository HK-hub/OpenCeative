//! MCP 配置校验、序列化、管理器约束与工具名规范测试。

mod common;

use std::sync::Arc;

use common::mcp::{UnreachableSessionFactory, http_config, stdio_config};
use common::mcp_handlers::{
    CREDENTIAL_REF, ECHO_TOOL_FULL, HTTP_MODERN_SERVER_NAME, MOCK_SERVER_NAME,
};
use oc_core::harness::mcp::mcp_tool_name;
use oc_core::harness::{
    DefaultMcpClientManager, McpClientManager, McpError, McpHandshakeMode, McpServerConfig,
    McpTransportConfig,
};
use serde_json::json;

#[test]
fn mcp_server_config_validate_rejects_invalid_inputs() {
    let valid_stdio = stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Auto);
    assert!(valid_stdio.validate().is_ok());
    let valid_http = http_config(
        HTTP_MODERN_SERVER_NAME,
        "https://example.com/mcp".to_owned(),
        McpHandshakeMode::Modern,
        Some(CREDENTIAL_REF),
    );
    assert!(valid_http.validate().is_ok());

    let mut invalid = valid_stdio.clone();
    invalid.name = " ".to_owned();
    assert!(matches!(
        invalid.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let mut invalid = valid_stdio.clone();
    invalid.name = "bad name!".to_owned();
    assert!(matches!(
        invalid.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let mut invalid = valid_stdio.clone();
    invalid.request_timeout_ms = 0;
    assert!(matches!(
        invalid.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let mut invalid = valid_stdio;
    if let McpTransportConfig::Stdio { command, .. } = &mut invalid.transport {
        command.clear();
    }
    assert!(matches!(
        invalid.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let invalid_url = http_config(
        HTTP_MODERN_SERVER_NAME,
        "ws://example.com/mcp".to_owned(),
        McpHandshakeMode::Auto,
        None,
    );
    assert!(matches!(
        invalid_url.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let mut invalid_header = http_config(
        HTTP_MODERN_SERVER_NAME,
        "https://example.com/mcp".to_owned(),
        McpHandshakeMode::Auto,
        None,
    );
    if let McpTransportConfig::StreamableHttp { headers, .. } = &mut invalid_header.transport {
        headers.insert("X-Test".to_owned(), "line1\nline2".to_owned());
    }
    assert!(matches!(
        invalid_header.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let invalid_ref = http_config(
        HTTP_MODERN_SERVER_NAME,
        "https://example.com/mcp".to_owned(),
        McpHandshakeMode::Auto,
        Some("  "),
    );
    assert!(matches!(
        invalid_ref.validate(),
        Err(McpError::InvalidConfig(_))
    ));

    let mut invalid_credential_header = http_config(
        HTTP_MODERN_SERVER_NAME,
        "https://example.com/mcp".to_owned(),
        McpHandshakeMode::Auto,
        None,
    );
    if let McpTransportConfig::StreamableHttp {
        credential_header,
        credential_prefix,
        ..
    } = &mut invalid_credential_header.transport
    {
        *credential_header = Some("  ".to_owned());
        *credential_prefix = Some("bad\n".to_owned());
    }
    assert!(matches!(
        invalid_credential_header.validate(),
        Err(McpError::InvalidConfig(_))
    ));
}

#[tokio::test]
async fn manager_rejects_duplicate_server_names_and_skips_disabled() {
    let duplicate = match DefaultMcpClientManager::new(
        vec![
            stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Auto),
            stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Legacy),
        ],
        Arc::new(UnreachableSessionFactory),
    ) {
        Ok(_) => panic!("重复服务器名应被拒绝"),
        Err(error) => error,
    };
    assert!(matches!(duplicate, McpError::InvalidConfig(_)));

    let mut disabled = stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Auto);
    disabled.enabled = false;
    let manager = DefaultMcpClientManager::new(vec![disabled], Arc::new(UnreachableSessionFactory))
        .expect("禁用配置不参与校验");
    let error = manager
        .list_tools(MOCK_SERVER_NAME)
        .await
        .expect_err("禁用服务器不可调用");
    assert_eq!(error, McpError::NotConnected(MOCK_SERVER_NAME.to_owned()));
}

#[test]
fn mcp_server_config_roundtrips_json_and_parses_handshake_modes() {
    let raw = json!([
        {
            "name": "local",
            "type": "stdio",
            "command": "mcp-server",
            "args": ["--stdio"],
            "env": {"MCP_MODE": "local"},
            "cwd": "/tmp",
            "handshake": "auto",
            "request_timeout_ms": 12_000,
        },
        {
            "name": "remote",
            "type": "streamable_http",
            "url": "https://example.com/mcp",
            "headers": {"X-Trace": "1"},
            "credential_ref": CREDENTIAL_REF,
            "credential_header": "X-Api-Key",
            "credential_prefix": "",
            "handshake": "modern",
        },
    ]);
    let configs: Vec<McpServerConfig> = serde_json::from_value(raw).expect("解析 MCP 配置");
    assert_eq!(configs.len(), 2);
    assert_eq!(configs[0].handshake, McpHandshakeMode::Auto);
    assert_eq!(configs[1].handshake, McpHandshakeMode::Modern);
    assert!(configs[0].enabled);
    assert!(configs[1].enabled);

    match &configs[0].transport {
        McpTransportConfig::Stdio {
            command,
            args,
            env,
            cwd,
        } => {
            assert_eq!(command, "mcp-server");
            assert_eq!(args.len(), 1);
            assert_eq!(args[0], "--stdio");
            assert_eq!(env.get("MCP_MODE").map(String::as_str), Some("local"));
            assert_eq!(cwd.as_deref(), Some("/tmp"));
        }
        other => panic!("期望 stdio 配置，实际：{other:?}"),
    }
    match &configs[1].transport {
        McpTransportConfig::StreamableHttp {
            url,
            headers,
            credential_ref,
            credential_header,
            credential_prefix,
            ..
        } => {
            assert_eq!(url, "https://example.com/mcp");
            assert_eq!(headers.get("X-Trace").map(String::as_str), Some("1"));
            assert_eq!(credential_ref.as_deref(), Some(CREDENTIAL_REF));
            assert_eq!(credential_header.as_deref(), Some("X-Api-Key"));
            assert_eq!(credential_prefix.as_deref(), Some(""));
        }
        other => panic!("期望 Streamable HTTP 配置，实际：{other:?}"),
    }

    let encoded = serde_json::to_value(&configs).expect("序列化 MCP 配置");
    let decoded: Vec<McpServerConfig> =
        serde_json::from_value(encoded).expect("往返反序列化 MCP 配置");
    assert_eq!(decoded, configs);
}

#[test]
fn mcp_tool_name_sanitizes_segments() {
    assert_eq!(mcp_tool_name("mock", "echo"), ECHO_TOOL_FULL);
    assert_eq!(
        mcp_tool_name("my server", "do.thing"),
        "mcp__my_server__do_thing"
    );
}
