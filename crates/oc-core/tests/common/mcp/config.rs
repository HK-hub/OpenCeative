//! MCP 测试配置与会话参数构造。

use std::collections::BTreeMap;

use oc_core::harness::{
    McpHandshakeMode, McpServerConfig, McpSessionOptions, McpSettings, McpTransportConfig,
};

use super::constants::{TEST_CLIENT_VERSION, TEST_TIMEOUT_MS};

/// 构造一个合法的 stdio MCP 服务器配置。
pub fn stdio_config(name: &str, handshake: McpHandshakeMode) -> McpServerConfig {
    McpServerConfig {
        name: name.to_owned(),
        enabled: true,
        transport: McpTransportConfig::Stdio {
            command: "mock-mcp-server".to_owned(),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
        },
        handshake,
        request_timeout_ms: TEST_TIMEOUT_MS,
        client_capabilities: Default::default(),
    }
}

/// 构造一个 Streamable HTTP MCP 服务器配置。
pub fn http_config(
    name: &str,
    url: String,
    handshake: McpHandshakeMode,
    credential_ref: Option<&str>,
) -> McpServerConfig {
    McpServerConfig {
        name: name.to_owned(),
        enabled: true,
        transport: McpTransportConfig::StreamableHttp {
            url,
            headers: BTreeMap::new(),
            credential_ref: credential_ref.map(str::to_owned),
            credential_header: None,
            credential_prefix: None,
            oauth: None,
        },
        handshake,
        request_timeout_ms: TEST_TIMEOUT_MS,
        client_capabilities: Default::default(),
    }
}

/// 构造测试用会话参数。
pub fn session_options(handshake: McpHandshakeMode, client_name: &str) -> McpSessionOptions {
    let defaults = McpSettings::default();
    McpSessionOptions {
        handshake,
        client_name: client_name.to_owned(),
        client_version: TEST_CLIENT_VERSION.to_owned(),
        timeout_ms: TEST_TIMEOUT_MS,
        max_list_pages: defaults.max_list_pages,
        resource_max_bytes: defaults.resource_max_bytes,
        auto_refresh: defaults.auto_refresh,
        client_capabilities: Default::default(),
    }
}

/// 创建未触发的取消令牌对。
pub fn cancel_channel() -> (
    tokio::sync::watch::Sender<bool>,
    tokio::sync::watch::Receiver<bool>,
) {
    tokio::sync::watch::channel(false)
}
