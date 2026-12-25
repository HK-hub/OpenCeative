//! MCP 客户端集成与契约测试：双代协议、stdio/Streamable HTTP 传输、
//! 工具发现/调用/错误映射、凭据注入、MRTR 与统一审批管线联动。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::mcp::{
    HttpMockServer, HttpRequestRecord, MockHttpResponse, MockReply, RPC_INVALID_PARAMS,
    RPC_METHOD_NOT_FOUND, StaticSessionFactory, TEST_CLIENT_VERSION, UnreachableSessionFactory,
    cancel_channel, http_config, session_options, spawn_stdio_mock, stdio_config,
};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::harness::credentials::{CredentialError, CredentialProvider, SecretString};
use oc_core::harness::mcp::{LEGACY_PROTOCOL_VERSION, STATELESS_PROTOCOL_VERSION, mcp_tool_name};
use oc_core::harness::{
    ChatProvider, ChatResponse, DefaultMcpClientManager, InMemoryToolRegistry, McpClientManager,
    McpError, McpHandshakeMode, McpProtocolEra, McpServerConfig, McpSession, MockProvider,
    ProviderToolCall, RmcpSession, RmcpSessionFactory, ToolRegistry, register_mcp_tools,
};
use oc_core::{CoreService, Store};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, ApprovalRisk, Event, EventKind,
    MessageRole, RequestId, RpcRequest, TurnResultStatus, TurnStartParams, TurnStartResult,
    methods,
};
use serde_json::{Value, json};
use tokio::sync::watch;

const MOCK_SERVER_NAME: &str = "mock";
const MODERN_SERVER_NAME: &str = "modern";
const HTTP_MODERN_SERVER_NAME: &str = "http-modern";
const HTTP_LEGACY_SERVER_NAME: &str = "http-legacy";
const ECHO_TOOL: &str = "echo";
const FAIL_TOOL: &str = "fail";
const ASK_TOOL: &str = "ask";
const DEPLOY_TOOL: &str = "deploy";
const ECHO_TOOL_FULL: &str = "mcp__mock__echo";
const FAIL_TOOL_FULL: &str = "mcp__mock__fail";
const LEGACY_MOCK_VERSION: &str = "2025-06-18";
const HTTP_LEGACY_VERSION: &str = "2024-11-05";
const LEGACY_SESSION_ID: &str = "session-1";
const REQUEST_STATE: &str = "state-1";
const CREDENTIAL_REF: &str = "credential:test/token";
const CREDENTIAL_SECRET: &str = "secret-token";
const REGION_VALUE: &str = "Zürich";
const REGION_HEADER_VALUE: &str = "=?base64?WsO8cmljaA==?=";
const COMPLETE_RESULT_TYPE: &str = "complete";
const INPUT_REQUIRED_RESULT_TYPE: &str = "input_required";
const SERVER_INFO_META_KEY: &str = "io.modelcontextprotocol/serverInfo";
const PROTOCOL_VERSION_META_KEY: &str = "io.modelcontextprotocol/protocolVersion";
const CLIENT_INFO_META_KEY: &str = "io.modelcontextprotocol/clientInfo";
const CLIENT_CAPABILITIES_META_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
const APPROVAL_POLL_ATTEMPTS: usize = 300;
const APPROVAL_POLL_INTERVAL: Duration = Duration::from_millis(10);
const E2E_TIMEOUT: Duration = Duration::from_secs(5);

/// 从 JSON-RPC 请求的 `params._meta` 读取指定扩展键。
fn request_meta<'a>(request: &'a Value, key: &str) -> Option<&'a Value> {
    request
        .pointer("/params/_meta")
        .and_then(|meta| meta.get(key))
}

fn tool_descriptor(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

fn tool_response(call_id: &str, tool_name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        content: None,
        tool_calls: vec![ProviderToolCall {
            id: call_id.to_owned(),
            name: tool_name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: Default::default(),
    }
}

fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        tool_calls: Vec::new(),
        usage: Default::default(),
    }
}

fn modern_discover_result() -> Value {
    json!({
        "resultType": COMPLETE_RESULT_TYPE,
        "supportedVersions": [STATELESS_PROTOCOL_VERSION],
        "capabilities": {"tools": {}},
        "ttlMs": 0,
        "cacheScope": "private",
        "_meta": {
            (SERVER_INFO_META_KEY): {"name": "mock-modern", "version": "2.0.0"},
        },
    })
}

fn legacy_stdio_handler(request: &Value) -> MockReply {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "initialize" => MockReply::result(json!({
            "protocolVersion": LEGACY_MOCK_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "mock-legacy", "version": "1.0.0"},
            "instructions": "legacy mock instructions",
        })),
        "tools/list" => {
            let cursor = request.pointer("/params/cursor").and_then(Value::as_str);
            if cursor == Some("page-2") {
                MockReply::result(json!({
                    "tools": [
                        tool_descriptor(FAIL_TOOL, "总是失败的工具", json!({"type": "object"})),
                    ],
                }))
            } else {
                MockReply::result(json!({
                    "tools": [
                        tool_descriptor(
                            ECHO_TOOL,
                            "回显文本",
                            json!({
                                "type": "object",
                                "properties": {"text": {"type": "string"}},
                                "required": ["text"],
                                "additionalProperties": false,
                            }),
                        ),
                    ],
                    "nextCursor": "page-2",
                }))
            }
        }
        "tools/call" => {
            let name = request
                .pointer("/params/name")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let arguments = request.pointer("/params/arguments");
            match name {
                ECHO_TOOL => {
                    let text = arguments
                        .and_then(|arguments| arguments.get("text"))
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    MockReply::result(json!({
                        "content": [{"type": "text", "text": format!("echo:{text}")}],
                    }))
                }
                FAIL_TOOL => MockReply::result(json!({
                    "content": [{"type": "text", "text": "boom"}],
                    "isError": true,
                })),
                other => MockReply::error(RPC_INVALID_PARAMS, format!("未知工具：{other}")),
            }
        }
        other => MockReply::error(RPC_METHOD_NOT_FOUND, format!("未支持的 mock 方法：{other}")),
    }
}

fn auto_legacy_handler(request: &Value) -> MockReply {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "server/discover" => MockReply::error(RPC_METHOD_NOT_FOUND, "Method not found"),
        "initialize" => MockReply::result(json!({
            "protocolVersion": LEGACY_PROTOCOL_VERSION,
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "mock-auto-legacy", "version": "1.0.0"},
        })),
        other => MockReply::error(RPC_METHOD_NOT_FOUND, format!("未支持的 mock 方法：{other}")),
    }
}

fn modern_call_tool_reply(request: &Value) -> MockReply {
    let question = request
        .pointer("/params/arguments/question")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let request_state = request
        .pointer("/params/requestState")
        .and_then(Value::as_str);
    if request_state == Some(REQUEST_STATE) {
        MockReply::result(json!({
            "resultType": COMPLETE_RESULT_TYPE,
            "content": [{"type": "text", "text": format!("answered:{question}")}],
        }))
    } else {
        MockReply::result(json!({
            "resultType": INPUT_REQUIRED_RESULT_TYPE,
            "inputRequests": {
                "approval": {"method": "roots/list"},
            },
            "requestState": REQUEST_STATE,
        }))
    }
}

fn modern_stdio_handler(request: &Value) -> MockReply {
    let method = request
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or_default();
    match method {
        "server/discover" => MockReply::result(modern_discover_result()),
        "tools/list" => MockReply::result(json!({
            "resultType": COMPLETE_RESULT_TYPE,
            "tools": [
                tool_descriptor(
                    ASK_TOOL,
                    "需要多轮输入的工具",
                    json!({
                        "type": "object",
                        "properties": {"question": {"type": "string"}},
                        "required": ["question"],
                        "additionalProperties": false,
                    }),
                ),
            ],
            "ttlMs": 0,
            "cacheScope": "private",
        })),
        "tools/call" => modern_call_tool_reply(request),
        other => MockReply::error(RPC_METHOD_NOT_FOUND, format!("未支持的 mock 方法：{other}")),
    }
}

fn http_modern_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    match request.method.as_str() {
        "GET" => MockHttpResponse::empty(405),
        "DELETE" => MockHttpResponse::empty(200),
        "POST" => {
            let Some(body) = request.body.as_ref() else {
                return MockHttpResponse::empty(400);
            };
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            let method = body
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            match method {
                "server/discover" => MockHttpResponse::json(
                    200,
                    json!({"jsonrpc": "2.0", "id": id, "result": modern_discover_result()}),
                )
                .with_header("Mcp-Session-Id", "should-not-stick"),
                "tools/list" => MockHttpResponse::json(
                    200,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "resultType": COMPLETE_RESULT_TYPE,
                            "tools": [
                                tool_descriptor(
                                    DEPLOY_TOOL,
                                    "部署到指定区域",
                                    json!({
                                        "type": "object",
                                        "properties": {
                                            "region": {
                                                "type": "string",
                                                "x-mcp-header": "Region",
                                            },
                                        },
                                        "required": ["region"],
                                        "additionalProperties": false,
                                    }),
                                ),
                            ],
                            "ttlMs": 0,
                            "cacheScope": "private",
                        },
                    }),
                ),
                "tools/call" => {
                    let region = body
                        .pointer("/params/arguments/region")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let result = json!({
                        "resultType": COMPLETE_RESULT_TYPE,
                        "content": [{"type": "text", "text": format!("deployed:{region}")}],
                    });
                    let message = json!({"jsonrpc": "2.0", "id": id, "result": result});
                    MockHttpResponse::sse(200, format!("event: message\ndata: {message}\n\n"))
                }
                other => MockHttpResponse::json(
                    500,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": RPC_METHOD_NOT_FOUND,
                            "message": format!("未支持的 mock 方法：{other}"),
                        },
                    }),
                ),
            }
        }
        _ => MockHttpResponse::empty(405),
    }
}

fn http_legacy_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    match request.method.as_str() {
        "GET" => MockHttpResponse::empty(405),
        "DELETE" => MockHttpResponse::empty(200),
        "POST" => {
            let Some(body) = request.body.as_ref() else {
                return MockHttpResponse::empty(400);
            };
            let method = body
                .get("method")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if method == "notifications/initialized" {
                return MockHttpResponse::empty(202);
            }
            let id = body.get("id").cloned().unwrap_or(Value::Null);
            match method {
                "initialize" => MockHttpResponse::json(
                    200,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "protocolVersion": HTTP_LEGACY_VERSION,
                            "capabilities": {"tools": {}},
                            "serverInfo": {"name": "http-legacy-mock", "version": "0.1.0"},
                        },
                    }),
                )
                .with_header("Mcp-Session-Id", LEGACY_SESSION_ID),
                "tools/list" => MockHttpResponse::json(
                    200,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "result": {
                            "tools": [
                                tool_descriptor(
                                    ECHO_TOOL,
                                    "回显文本",
                                    json!({
                                        "type": "object",
                                        "properties": {"text": {"type": "string"}},
                                        "required": ["text"],
                                        "additionalProperties": false,
                                    }),
                                ),
                            ],
                        },
                    }),
                ),
                "tools/call" => {
                    let text = body
                        .pointer("/params/arguments/text")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    MockHttpResponse::json(
                        200,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "content": [
                                    {"type": "text", "text": format!("http-echo:{text}")},
                                ],
                            },
                        }),
                    )
                }
                other => MockHttpResponse::json(
                    200,
                    json!({
                        "jsonrpc": "2.0",
                        "id": id,
                        "error": {
                            "code": RPC_METHOD_NOT_FOUND,
                            "message": format!("未支持的 mock 方法：{other}"),
                        },
                    }),
                ),
            }
        }
        _ => MockHttpResponse::empty(405),
    }
}

struct StaticCredentialProvider;

impl CredentialProvider for StaticCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        if reference == CREDENTIAL_REF {
            Ok(SecretString::new(CREDENTIAL_SECRET))
        } else {
            Err(CredentialError::NotFound(reference.to_owned()))
        }
    }
}

struct MissingCredentialProvider;

impl CredentialProvider for MissingCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        Err(CredentialError::NotFound(reference.to_owned()))
    }
}

async fn wait_for_approval_request(store: &Store, session_id: &str) -> Event {
    for _ in 0..APPROVAL_POLL_ATTEMPTS {
        let events = store
            .list_events(session_id, 0, 100)
            .await
            .expect("读取事件");
        if let Some(event) = events
            .events
            .into_iter()
            .find(|event| event.kind == EventKind::ApprovalRequested)
        {
            return event;
        }
        tokio::time::sleep(APPROVAL_POLL_INTERVAL).await;
    }
    panic!("等待审批请求事件超时");
}

#[tokio::test]
async fn legacy_stdio_manager_discovers_calls_and_registers_tools() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(legacy_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Legacy, "opencreative-legacy-test"),
    )
    .await
    .expect("legacy stdio 会话应建立");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Legacy);
    assert_eq!(info.protocol_version, LEGACY_MOCK_VERSION);
    assert_eq!(
        info.instructions.as_deref(),
        Some("legacy mock instructions")
    );
    assert_eq!(info.server_info["name"], "mock-legacy");

    let initialize = log.requests_for("initialize");
    assert_eq!(initialize.len(), 1);
    assert_eq!(
        initialize[0].pointer("/params/protocolVersion"),
        Some(&json!(LEGACY_PROTOCOL_VERSION))
    );
    assert_eq!(
        initialize[0].pointer("/params/clientInfo/name"),
        Some(&json!("opencreative-legacy-test"))
    );
    log.wait_for_notification("notifications/initialized").await;
    assert_eq!(
        log.notifications(),
        vec!["notifications/initialized".to_owned()]
    );

    let session: Arc<dyn McpSession> = Arc::new(session);
    let factory = Arc::new(StaticSessionFactory::new(Arc::clone(&session)));
    let manager = Arc::new(
        DefaultMcpClientManager::new(
            vec![stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Legacy)],
            factory.clone(),
        )
        .expect("MCP 管理器配置合法"),
    );
    assert!(manager.connection_info(MOCK_SERVER_NAME).await.is_none());

    let tools = manager
        .list_tools(MOCK_SERVER_NAME)
        .await
        .expect("工具发现应成功");
    let names: Vec<&str> = tools.iter().map(|tool| tool.name.as_str()).collect();
    assert_eq!(names, vec![ECHO_TOOL, FAIL_TOOL]);
    assert_eq!(tools[0].description, "回显文本");
    assert_eq!(tools[0].input_schema["required"], json!(["text"]));
    let connected = manager
        .connection_info(MOCK_SERVER_NAME)
        .await
        .expect("管理器应保留连接信息");
    assert_eq!(connected.era, McpProtocolEra::Legacy);
    assert_eq!(factory.connect_count(), 1);

    let list_requests = log.requests_for("tools/list");
    assert_eq!(list_requests.len(), 2, "分页发现应发送两次 tools/list");
    assert_eq!(
        list_requests[1].pointer("/params/cursor"),
        Some(&json!("page-2"))
    );
    manager
        .list_tools(MOCK_SERVER_NAME)
        .await
        .expect("第二次读取应命中缓存");
    assert_eq!(log.requests_for("tools/list").len(), 2);
    manager
        .refresh_tools(MOCK_SERVER_NAME)
        .await
        .expect("刷新应重新发现");
    assert_eq!(log.requests_for("tools/list").len(), 4);

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let echoed = manager
        .call_tool(
            MOCK_SERVER_NAME,
            ECHO_TOOL,
            json!({"text": "hi"}),
            cancel_rx.clone(),
        )
        .await
        .expect("echo 调用应成功");
    assert_eq!(echoed.content, "echo:hi");
    assert!(!echoed.is_error);

    let failed = manager
        .call_tool(MOCK_SERVER_NAME, FAIL_TOOL, json!({}), cancel_rx.clone())
        .await
        .expect("isError 结果仍是协议层成功");
    assert_eq!(failed.content, "boom");
    assert!(failed.is_error);

    let rpc_error = manager
        .call_tool(MOCK_SERVER_NAME, "missing", json!({}), cancel_rx.clone())
        .await
        .expect_err("未知工具应映射为 JSON-RPC 错误");
    assert!(
        matches!(rpc_error, McpError::Rpc { code, .. } if code == RPC_INVALID_PARAMS),
        "实际错误：{rpc_error:?}"
    );

    let protocol_error = manager
        .call_tool(
            MOCK_SERVER_NAME,
            ECHO_TOOL,
            json!("not-an-object"),
            cancel_rx,
        )
        .await
        .expect_err("非对象参数应在本地拒绝");
    assert!(matches!(protocol_error, McpError::Protocol(_)));

    let (_paused_tx, paused_rx) = watch::channel(true);
    let cancelled = manager
        .call_tool(MOCK_SERVER_NAME, ECHO_TOOL, json!({"text": "x"}), paused_rx)
        .await
        .expect_err("已取消令牌应立即返回");
    assert_eq!(cancelled, McpError::Cancelled);

    let registry = InMemoryToolRegistry::new();
    let manager_trait: Arc<dyn McpClientManager> = manager.clone();
    let registered = register_mcp_tools(
        &registry,
        Arc::clone(&manager_trait),
        &[MOCK_SERVER_NAME.to_owned()],
    )
    .await
    .expect("注册 MCP 工具应成功");
    assert_eq!(
        registered,
        vec![ECHO_TOOL_FULL.to_owned(), FAIL_TOOL_FULL.to_owned()]
    );
    let tool = registry.get(ECHO_TOOL_FULL).expect("echo 应已注册");
    assert_eq!(tool.name(), ECHO_TOOL_FULL);
    assert_eq!(tool.description(), "回显文本");
    assert_eq!(tool.risk(), ApprovalRisk::Medium);
    assert!(tool.capabilities().mutating);
    assert!(tool.capabilities().network);

    let conflict = register_mcp_tools(
        &registry,
        Arc::clone(&manager_trait),
        &[MOCK_SERVER_NAME.to_owned()],
    )
    .await
    .expect_err("重复注册应报告冲突");
    assert_eq!(conflict, McpError::ToolConflict(ECHO_TOOL_FULL.to_owned()));

    let missing = manager
        .list_tools("unknown-server")
        .await
        .expect_err("未知服务器应返回 NotConnected");
    assert_eq!(missing, McpError::NotConnected("unknown-server".to_owned()));

    manager.close_server(MOCK_SERVER_NAME).await;
    assert!(manager.connection_info(MOCK_SERVER_NAME).await.is_none());
    mock_task.abort();
}

#[tokio::test]
async fn auto_mode_falls_back_to_legacy_when_discover_is_rejected() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(auto_legacy_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Auto, "opencreative-auto-test"),
    )
    .await
    .expect("Auto 模式应回退到 legacy 握手");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Legacy);
    assert_eq!(info.protocol_version, LEGACY_PROTOCOL_VERSION);
    assert_eq!(
        log.methods(),
        vec!["server/discover".to_owned(), "initialize".to_owned(),]
    );
    let discover = &log.requests_for("server/discover")[0];
    assert_eq!(
        request_meta(discover, PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    let initialize = &log.requests_for("initialize")[0];
    assert_eq!(
        initialize.pointer("/params/protocolVersion"),
        Some(&json!(LEGACY_PROTOCOL_VERSION))
    );
    log.wait_for_notification("notifications/initialized").await;
    assert_eq!(
        log.notifications(),
        vec!["notifications/initialized".to_owned()]
    );
    mock_task.abort();
}

#[tokio::test]
async fn auto_mode_negotiates_stateless_protocol_and_drives_mrtr() {
    let ((reader, writer), log, mock_task) = spawn_stdio_mock(modern_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Auto, "opencreative-modern-test"),
    )
    .await
    .expect("现代协议握手应成功");

    let info = session.info();
    assert_eq!(info.era, McpProtocolEra::Stateless2026);
    assert_eq!(info.protocol_version, STATELESS_PROTOCOL_VERSION);
    assert_eq!(info.server_info["name"], "mock-modern");
    assert!(
        log.notifications().is_empty(),
        "无状态协议不得发送 notifications/initialized"
    );

    let session: Arc<dyn McpSession> = Arc::new(session);
    let manager = DefaultMcpClientManager::new(
        vec![stdio_config(MODERN_SERVER_NAME, McpHandshakeMode::Auto)],
        Arc::new(StaticSessionFactory::new(Arc::clone(&session))),
    )
    .expect("管理器配置合法");

    let tools = manager
        .list_tools(MODERN_SERVER_NAME)
        .await
        .expect("现代协议工具发现应成功");
    assert_eq!(tools.len(), 1);
    assert_eq!(tools[0].name, ASK_TOOL);

    let list_request = &log.requests_for("tools/list")[0];
    assert_eq!(
        request_meta(list_request, PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    assert_eq!(
        request_meta(list_request, CLIENT_INFO_META_KEY).and_then(|info| info.get("name")),
        Some(&json!("opencreative-modern-test"))
    );
    assert!(
        request_meta(list_request, CLIENT_CAPABILITIES_META_KEY).is_some(),
        "无状态请求必须携带 clientCapabilities"
    );

    let (_cancel_tx, cancel_rx) = cancel_channel();
    let result = manager
        .call_tool(
            MODERN_SERVER_NAME,
            ASK_TOOL,
            json!({"question": "天气如何？"}),
            cancel_rx,
        )
        .await
        .expect("MRTR 调用应完成");
    assert_eq!(result.content, "answered:天气如何？");
    assert!(!result.is_error);

    let calls = log.requests_for("tools/call");
    assert_eq!(calls.len(), 2, "应进行一次 input_required 重试");
    assert!(calls[0].pointer("/params/inputResponses").is_none());
    assert_eq!(
        calls[1].pointer("/params/requestState"),
        Some(&json!(REQUEST_STATE))
    );
    assert_eq!(
        calls[1].pointer("/params/inputResponses/approval/roots"),
        Some(&json!([]))
    );
    assert_eq!(
        calls[1].pointer("/params/arguments/question"),
        Some(&json!("天气如何？"))
    );
    assert_eq!(
        request_meta(&calls[1], PROTOCOL_VERSION_META_KEY),
        Some(&json!(STATELESS_PROTOCOL_VERSION))
    );
    assert!(log.notifications().is_empty());
    mock_task.abort();
}

#[tokio::test]
async fn streamable_http_modern_uses_stateless_headers_and_bearer_credential() {
    let server = HttpMockServer::start(http_modern_handler).await;
    let mut config = http_config(
        HTTP_MODERN_SERVER_NAME,
        server.endpoint(),
        McpHandshakeMode::Auto,
        Some(CREDENTIAL_REF),
    );
    if let oc_core::harness::McpTransportConfig::StreamableHttp { headers, .. } =
        &mut config.transport
    {
        headers.insert("X-Custom-Trace".to_owned(), "trace-123".to_owned());
    }
    let manager = Arc::new(
        DefaultMcpClientManager::new(
            vec![config],
            Arc::new(RmcpSessionFactory::new(
                Arc::new(StaticCredentialProvider),
                "opencreative-http-test",
                TEST_CLIENT_VERSION,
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
                TEST_CLIENT_VERSION,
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
            TEST_CLIENT_VERSION,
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

#[tokio::test]
async fn mcp_tool_runs_through_shared_approval_pipeline() {
    let root = temp_root("opencreative-mcp-test");
    let (store, session_id) = setup_session(&root).await;
    let claim = store
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let ((reader, writer), log, mock_task) = spawn_stdio_mock(legacy_stdio_handler);
    let session = RmcpSession::connect_io(
        reader,
        writer,
        session_options(McpHandshakeMode::Legacy, "opencreative-e2e-test"),
    )
    .await
    .expect("legacy mock 会话应建立");
    let session: Arc<dyn McpSession> = Arc::new(session);
    let manager: Arc<dyn McpClientManager> = Arc::new(
        DefaultMcpClientManager::new(
            vec![stdio_config(MOCK_SERVER_NAME, McpHandshakeMode::Legacy)],
            Arc::new(StaticSessionFactory::new(Arc::clone(&session))),
        )
        .expect("管理器配置合法"),
    );

    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_mcp", ECHO_TOOL_FULL, r#"{"text":"hello-mcp"}"#),
        final_response("MCP 调用完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let service = CoreService::with_provider(
        store.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        TEST_CLIENT_VERSION.to_owned(),
        provider_dyn,
    )
    .expect("CoreService 配置应成功");

    let registered = service
        .attach_mcp_tools(manager, &[MOCK_SERVER_NAME.to_owned()])
        .await
        .expect("注册 MCP 工具应成功");
    assert_eq!(
        registered,
        vec![ECHO_TOOL_FULL.to_owned(), FAIL_TOOL_FULL.to_owned()]
    );

    let mut turn_state = initialized_state(&service).await;
    let mut approval_state = initialized_state(&service).await;
    let turn_service = service.clone();
    let turn_session = session_id.clone();
    let turn_task = tokio::spawn(async move {
        let request = RpcRequest::from_params(
            RequestId::Integer(2),
            methods::TURN_START,
            &TurnStartParams {
                session_id: turn_session,
                client_id: "client-a".to_owned(),
                lease_epoch,
                prompt: "调用 MCP echo 工具".to_owned(),
            },
        )
        .expect("构造 turn 请求");
        turn_service.handle(&mut turn_state, request).await
    });

    let approval_event = wait_for_approval_request(&store, &session_id).await;
    assert_eq!(approval_event.payload.get("call_index"), Some(&json!(0)));
    assert!(
        approval_event
            .payload
            .get("arguments_digest")
            .and_then(Value::as_str)
            .is_some_and(|digest| !digest.is_empty()),
        "审批事件应携带参数摘要"
    );
    let approval_id = approval_event
        .payload
        .get("approval_id")
        .and_then(Value::as_str)
        .expect("审批事件应包含 approval_id")
        .to_owned();

    let approval_response = service
        .handle(
            &mut approval_state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::APPROVAL_RESPOND,
                &ApprovalRespondParams {
                    session_id: session_id.clone(),
                    approval_id,
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    decision: ApprovalDecision::Allow,
                },
            )
            .expect("构造审批响应请求"),
        )
        .await;
    let approval: ApprovalRespondResult =
        serde_json::from_value(approval_response.result.expect("approval.respond 应成功"))
            .expect("解析审批结果");
    assert!(approval.resolved);

    let turn_response = tokio::time::timeout(E2E_TIMEOUT, turn_task)
        .await
        .expect("turn 不应超时")
        .expect("turn 任务可 join");
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("解析 turn 结果");
    assert_eq!(turn_result.status, TurnResultStatus::Completed);
    assert_eq!(turn_result.final_response, "MCP 调用完成");

    let messages = store.list_messages(&session_id).await.expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("应写入 MCP 工具结果消息");
    assert_eq!(tool_message.content, "echo:hello-mcp");
    assert_eq!(tool_message.tool_call_id.as_deref(), Some("call_mcp"));

    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let kinds: Vec<EventKind> = events.events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&EventKind::ApprovalRequested));
    assert!(kinds.contains(&EventKind::ApprovalResolved));
    assert!(kinds.contains(&EventKind::TurnCompleted));

    let calls = log.requests_for("tools/call");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].pointer("/params/name"), Some(&json!(ECHO_TOOL)));
    assert_eq!(
        calls[0].pointer("/params/arguments/text"),
        Some(&json!("hello-mcp"))
    );
    mock_task.abort();
}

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
    if let oc_core::harness::McpTransportConfig::Stdio { command, .. } = &mut invalid.transport {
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
    if let oc_core::harness::McpTransportConfig::StreamableHttp { headers, .. } =
        &mut invalid_header.transport
    {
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
    if let oc_core::harness::McpTransportConfig::StreamableHttp {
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
fn mcp_server_config_roundtrips_json_and_accepts_handshake_aliases() {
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
            "handshake": "discover",
        },
    ]);
    let configs: Vec<McpServerConfig> = serde_json::from_value(raw).expect("解析 MCP 配置");
    assert_eq!(configs.len(), 2);
    assert_eq!(configs[0].handshake, McpHandshakeMode::Auto);
    assert_eq!(configs[1].handshake, McpHandshakeMode::Modern);
    assert!(configs[0].enabled);
    assert!(configs[1].enabled);

    match &configs[0].transport {
        oc_core::harness::McpTransportConfig::Stdio {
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
        oc_core::harness::McpTransportConfig::StreamableHttp {
            url,
            headers,
            credential_ref,
            credential_header,
            credential_prefix,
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
