//! MCP 客户端测试共享常量、Provider 响应辅助与协议对端 handler。

use std::time::Duration;

use oc_core::Repositories;
use oc_core::harness::credentials::{CredentialError, CredentialProvider, SecretString};
use oc_core::harness::mcp::{LEGACY_PROTOCOL_VERSION, STATELESS_PROTOCOL_VERSION};
use oc_core::harness::{ChatResponse, ProviderToolCall};
use oc_protocol::{Event, EventKind};
use serde_json::{Value, json};

use super::mcp::{
    HttpRequestRecord, MockHttpResponse, MockReply, RPC_INVALID_PARAMS, RPC_METHOD_NOT_FOUND,
};

/// 测试用 legacy stdio 服务器名。
pub const MOCK_SERVER_NAME: &str = "mock";
/// 测试用现代协议 stdio 服务器名。
pub const MODERN_SERVER_NAME: &str = "modern";
/// 测试用现代协议 HTTP 服务器名。
pub const HTTP_MODERN_SERVER_NAME: &str = "http-modern";
/// 测试用 legacy HTTP 服务器名。
pub const HTTP_LEGACY_SERVER_NAME: &str = "http-legacy";
/// legacy mock 暴露的回显工具名。
pub const ECHO_TOOL: &str = "echo";
/// legacy mock 暴露的失败工具名。
pub const FAIL_TOOL: &str = "fail";
/// 现代 mock 暴露的多轮输入工具名。
pub const ASK_TOOL: &str = "ask";
/// HTTP 现代 mock 暴露的部署工具名。
pub const DEPLOY_TOOL: &str = "deploy";
/// 注册后的完整 MCP 回显工具名。
pub const ECHO_TOOL_FULL: &str = "mcp__mock__echo";
/// 注册后的完整 MCP 失败工具名。
pub const FAIL_TOOL_FULL: &str = "mcp__mock__fail";
/// legacy stdio mock 协商版本。
pub const LEGACY_MOCK_VERSION: &str = "2025-06-18";
/// legacy HTTP mock 协商版本。
pub const HTTP_LEGACY_VERSION: &str = "2024-11-05";
/// legacy HTTP 会话头值。
pub const LEGACY_SESSION_ID: &str = "session-1";
/// MRTR 重试状态值。
pub const REQUEST_STATE: &str = "state-1";
/// 测试凭据引用。
pub const CREDENTIAL_REF: &str = "credential:test/token";
/// 测试凭据明文。
pub const CREDENTIAL_SECRET: &str = "secret-token";
/// 测试地区参数值。
pub const REGION_VALUE: &str = "Zürich";
/// 测试地区头编码值。
pub const REGION_HEADER_VALUE: &str = "=?base64?WsO8cmljaA==?=";
/// 完成态结果类型。
pub const COMPLETE_RESULT_TYPE: &str = "complete";
/// 需要进一步输入的结果类型。
pub const INPUT_REQUIRED_RESULT_TYPE: &str = "input_required";
/// serverInfo 元数据键。
pub const SERVER_INFO_META_KEY: &str = "io.modelcontextprotocol/serverInfo";
/// 协议版本元数据键。
pub const PROTOCOL_VERSION_META_KEY: &str = "io.modelcontextprotocol/protocolVersion";
/// 客户端信息元数据键。
pub const CLIENT_INFO_META_KEY: &str = "io.modelcontextprotocol/clientInfo";
/// 客户端能力元数据键。
pub const CLIENT_CAPABILITIES_META_KEY: &str = "io.modelcontextprotocol/clientCapabilities";
/// 等待审批事件的最大轮询次数。
pub const APPROVAL_POLL_ATTEMPTS: usize = 300;
/// 等待审批事件的轮询间隔。
pub const APPROVAL_POLL_INTERVAL: Duration = Duration::from_millis(10);
/// 端到端审批测试超时时间。
pub const E2E_TIMEOUT: Duration = Duration::from_secs(5);

/// 从 JSON-RPC 请求的 `params._meta` 读取指定扩展键。
pub fn request_meta<'a>(request: &'a Value, key: &str) -> Option<&'a Value> {
    request
        .pointer("/params/_meta")
        .and_then(|meta| meta.get(key))
}

/// 构造 MCP 工具描述 JSON。
pub fn tool_descriptor(name: &str, description: &str, input_schema: Value) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": input_schema,
    })
}

/// 构造带单个工具调用的模型响应。
pub fn tool_response(call_id: &str, tool_name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        content: None,
        reasoning: Vec::new(),
        tool_calls: vec![ProviderToolCall {
            id: call_id.to_owned(),
            name: tool_name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

/// 构造最终文本模型响应。
pub fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: Default::default(),
        structured_output: None,
        finish_reason: None,
    }
}

/// 构造现代协议 `server/discover` 响应。
pub fn modern_discover_result() -> Value {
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

/// legacy stdio 协议对端 handler。
pub fn legacy_stdio_handler(request: &Value) -> MockReply {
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

/// Auto 模式回退 legacy 的 handler。
pub fn auto_legacy_handler(request: &Value) -> MockReply {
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

/// 现代协议多轮输入工具响应。
pub fn modern_call_tool_reply(request: &Value) -> MockReply {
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

/// 现代 stdio 协议对端 handler。
pub fn modern_stdio_handler(request: &Value) -> MockReply {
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

/// 现代协议 Streamable HTTP handler。
pub fn http_modern_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    match request.method.as_str() {
        "GET" => MockHttpResponse::empty(405),
        "DELETE" => MockHttpResponse::empty(200),
        "POST" => handle_http_modern_post(request),
        _ => MockHttpResponse::empty(405),
    }
}

fn handle_http_modern_post(request: &HttpRequestRecord) -> MockHttpResponse {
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

/// legacy 协议 Streamable HTTP handler。
pub fn http_legacy_handler(request: &HttpRequestRecord) -> MockHttpResponse {
    match request.method.as_str() {
        "GET" => MockHttpResponse::empty(405),
        "DELETE" => MockHttpResponse::empty(200),
        "POST" => handle_http_legacy_post(request),
        _ => MockHttpResponse::empty(405),
    }
}

fn handle_http_legacy_post(request: &HttpRequestRecord) -> MockHttpResponse {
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

/// 固定返回测试凭据的 provider。
pub struct StaticCredentialProvider;

impl CredentialProvider for StaticCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        if reference == CREDENTIAL_REF {
            Ok(SecretString::from(CREDENTIAL_SECRET))
        } else {
            Err(CredentialError::NotFound(reference.to_owned()))
        }
    }
}

/// 始终无法解析凭据的 provider。
pub struct MissingCredentialProvider;

impl CredentialProvider for MissingCredentialProvider {
    fn resolve(&self, reference: &str) -> Result<SecretString, CredentialError> {
        Err(CredentialError::NotFound(reference.to_owned()))
    }
}

/// 轮询等待审批请求事件。
pub async fn wait_for_approval_request(repositories: &Repositories, session_id: &str) -> Event {
    for _ in 0..APPROVAL_POLL_ATTEMPTS {
        let events = repositories
            .events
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
