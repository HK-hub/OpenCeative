//! MCP P2：OAuth/能力配置校验与 Sampling 处理器。

use std::collections::BTreeMap;
use std::sync::Arc;

use oc_core::harness::{
    ChatResponse, DenyMcpServerRequestHandler, McpClientCapabilities, McpElicitationAction,
    McpElicitationRequest, McpOAuthConfig, McpSamplingMessage, McpSamplingRequest, McpServerConfig,
    McpServerRequestHandler, McpTransportConfig, MockProvider, ProviderMcpServerRequestHandler,
};

#[test]
fn mcp_config_accepts_oauth_and_explicit_capabilities() {
    let config = McpServerConfig {
        name: "secure".to_owned(),
        enabled: true,
        transport: McpTransportConfig::StreamableHttp {
            url: "https://mcp.example.com/mcp".to_owned(),
            headers: BTreeMap::new(),
            credential_ref: None,
            credential_header: None,
            credential_prefix: None,
            oauth: Some(McpOAuthConfig {
                client_id: "client".to_owned(),
                client_secret_ref: "credential:env/MCP_CLIENT_SECRET".to_owned(),
                scopes: vec!["mcp:tools".to_owned()],
                resource: Some("https://mcp.example.com".to_owned()),
            }),
        },
        handshake: Default::default(),
        request_timeout_ms: 10_000,
        client_capabilities: McpClientCapabilities {
            sampling: true,
            elicitation: false,
            tasks: true,
        },
    };
    config.validate().expect("配置合法");
    let encoded = serde_json::to_string(&config).expect("序列化");
    let decoded: McpServerConfig = serde_json::from_str(&encoded).expect("反序列化");
    assert_eq!(decoded, config);
}

#[test]
fn mcp_config_rejects_oauth_without_secret_reference() {
    let config = McpServerConfig {
        name: "secure".to_owned(),
        enabled: true,
        transport: McpTransportConfig::StreamableHttp {
            url: "https://mcp.example.com/mcp".to_owned(),
            headers: BTreeMap::new(),
            credential_ref: None,
            credential_header: None,
            credential_prefix: None,
            oauth: Some(McpOAuthConfig {
                client_id: "client".to_owned(),
                client_secret_ref: " ".to_owned(),
                scopes: Vec::new(),
                resource: None,
            }),
        },
        handshake: Default::default(),
        request_timeout_ms: 10_000,
        client_capabilities: Default::default(),
    };
    assert!(config.validate().is_err());
}

#[tokio::test]
async fn provider_sampling_handler_uses_current_model_without_tools() {
    let provider = Arc::new(MockProvider::new(vec![ChatResponse {
        content: Some("采样回答".to_owned()),
        ..ChatResponse::default()
    }]));
    let handler = ProviderMcpServerRequestHandler::new(provider.clone(), "gpt-4o-mini");
    let response = handler
        .sample(McpSamplingRequest {
            system_prompt: Some("仅回答一句话".to_owned()),
            messages: vec![McpSamplingMessage {
                role: "user".to_owned(),
                content: "你好".to_owned(),
            }],
            max_tokens: 100,
        })
        .await
        .expect("Sampling 成功");
    assert_eq!(response.text, "采样回答");
    assert_eq!(response.model, "gpt-4o-mini");
    let request = &provider.recorded_requests()[0];
    assert!(request.tools.is_empty());
    assert_eq!(request.max_output_tokens, Some(100));

    let declined = handler
        .elicit(McpElicitationRequest {
            message: "请填写".to_owned(),
            schema: None,
            url: None,
        })
        .await
        .expect("Elicitation 返回决定");
    assert_eq!(declined.action, McpElicitationAction::Decline);
}

#[tokio::test]
async fn deny_handler_rejects_sampling() {
    let handler = DenyMcpServerRequestHandler;
    let error = handler
        .sample(McpSamplingRequest {
            system_prompt: None,
            messages: Vec::new(),
            max_tokens: 16,
        })
        .await
        .expect_err("默认必须拒绝 Sampling");
    assert!(error.contains("未配置"));
}
