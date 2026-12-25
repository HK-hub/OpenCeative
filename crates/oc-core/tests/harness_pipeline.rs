//! 验证工具执行管线、执行环境 fail-closed、策略/护栏、Schema 校验、
//! 结果溢出与启动恢复的端到端联动。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use bytes::Bytes;
use oc_core::harness::{
    AgentDriver, AutoApprovalGateway, ByteStream, CancelToken, ChatMessage, ChatProvider,
    ChatRequest, ChatResponse, DefaultToolResultPolicy, HarnessSettings, HttpTransport,
    InMemoryToolRegistry, MockProvider, OpenAiChatConfig, OpenAiChatProvider, PolicyAction,
    PolicyEngine, ProviderFuture, ProviderToolCall, ToolResultPolicy, TransportError,
    TransportRequest, TransportResponse, collect_response,
};
use oc_core::{
    ConfigScopeType, ConfigService, ConfigWrite, ConnectionState, CoreService,
    DefaultConfigValidator, KEY_EXECUTION_ENVIRONMENT, RunSnapshot, Store,
};
use oc_protocol::{
    ApprovalDecision, ClientInfo, CreateSessionParams, EventKind, HealthResult, InitializeParams,
    MessageRole, PROTOCOL_VERSION, RequestId, RpcRequest, TurnResultStatus, capabilities, methods,
    tools,
};

const AUTH_TOKEN: &str = "secret-token";

fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "opencreative-pipeline-test-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&root).expect("临时目录");
    root
}

async fn setup_session(root: &std::path::Path) -> (Store, PathBuf, String) {
    let project_path = root.join("project");
    fs::create_dir_all(&project_path).expect("项目目录");
    fs::write(project_path.join("hello.txt"), "你好，世界").expect("写入测试文件");
    let store = Store::open(root.join("core.db")).await.expect("打开存储");
    let project = store
        .add_project(
            project_path.to_string_lossy().into_owned(),
            "demo".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = store
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "pipeline".to_owned(),
            cwd: None,
            worktree: None,
        })
        .await
        .expect("创建会话");
    (store, project_path, session.id)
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

async fn initialized_state(service: &CoreService) -> ConnectionState {
    let mut state = ConnectionState::default();
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: PROTOCOL_VERSION.to_owned(),
                    client: ClientInfo {
                        name: "pipeline-test".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: vec![
                        capabilities::AGENT_TURN.to_owned(),
                        capabilities::TOOL_APPROVAL.to_owned(),
                    ],
                    auth_token: AUTH_TOKEN.to_owned(),
                },
            )
            .expect("初始化请求"),
        )
        .await;
    assert!(response.error.is_none(), "initialize 应成功");
    state
}

#[tokio::test]
async fn sandboxed_config_fails_closed_for_tool_execution() {
    let root = temp_root();
    let (store, _project_path, session_id) = setup_session(&root).await;
    let config = ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator));
    config
        .set(ConfigWrite {
            config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!("sandboxed"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: Some("验证 fail closed".to_owned()),
        })
        .await
        .expect("写入 sandboxed");

    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_cmd",
            tools::RUN_COMMAND,
            r#"{"program":"rustc","args":["--version"]}"#,
        ),
        final_response("已处理"),
    ]));
    let driver = AgentDriver::new(
        store.clone(),
        provider as Arc<dyn ChatProvider>,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        Arc::new(PolicyEngine::default_code().with_rule(tools::RUN_COMMAND, PolicyAction::Allow)),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        Arc::new(HarnessSettings::default()),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "运行 rustc".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成并返回工具错误");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "已处理");

    let messages = store.list_messages(&session_id).await.expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("存在工具结果消息");
    assert!(
        tool_message.content.contains("沙箱执行后端尚未实现"),
        "应明确报告沙箱不可用，实际：{}",
        tool_message.content
    );
    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::ToolCallCompleted
            && event
                .payload
                .get("status")
                .and_then(serde_json::Value::as_str)
                == Some("execution_environment_error")
    }));
}

#[tokio::test]
async fn health_reports_configured_execution_environment() {
    let root = temp_root();
    let (store, _project_path, _session_id) = setup_session(&root).await;
    let service = CoreService::new(store.clone(), AUTH_TOKEN, "0.1.0").expect("创建服务");
    let mut state = initialized_state(&service).await;
    let config = ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator));
    config
        .set(ConfigWrite {
            config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!("sandboxed"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入 sandboxed");
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params::<()>(RequestId::Integer(2), methods::RUNTIME_HEALTH, &())
                .expect("health 请求"),
        )
        .await;
    let health: HealthResult =
        serde_json::from_value(response.result.expect("health 成功")).expect("解析 health");
    assert_eq!(health.execution_environment, "sandboxed");
    assert!(!health.sandboxed, "沙箱后端未实现时不得报告 sandboxed=true");
}

#[tokio::test]
async fn policy_deny_and_schema_validation_block_execution() {
    let root = temp_root();
    let (store, _project_path, session_id) = setup_session(&root).await;

    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_read", tools::READ_FILE, r#"{"path":"hello.txt"}"#),
        final_response("策略拒绝"),
    ]));
    let driver = AgentDriver::new(
        store.clone(),
        provider as Arc<dyn ChatProvider>,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        Arc::new(PolicyEngine::default_code().with_rule(tools::READ_FILE, PolicyAction::Deny)),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        Arc::new(HarnessSettings::default()),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取文件".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    let messages = store.list_messages(&session_id).await.expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("工具消息");
    assert!(tool_message.content.contains("策略禁止"));
    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::ToolCallCompleted
            && event
                .payload
                .get("status")
                .and_then(serde_json::Value::as_str)
                == Some("denied")
    }));

    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_schema",
            tools::READ_FILE,
            r#"{"path":"hello.txt","unexpected":true}"#,
        ),
        final_response("参数错误"),
    ]));
    let driver = AgentDriver::new(
        store.clone(),
        provider as Arc<dyn ChatProvider>,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        Arc::new(PolicyEngine::default_code()),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        Arc::new(HarnessSettings::default()),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取文件".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    let messages = store.list_messages(&session_id).await.expect("读取消息");
    let last_tool_message = messages
        .iter()
        .rev()
        .find(|message| message.role == MessageRole::Tool)
        .expect("工具消息");
    assert!(
        last_tool_message.content.contains("schema")
            && last_tool_message
                .content
                .contains("Additional properties are not allowed")
            && last_tool_message.content.contains("unexpected"),
        "应返回 schema 校验错误，实际：{}",
        last_tool_message.content
    );
}

#[test]
fn json_schema_validator_supports_refs_and_reports_instance_path() {
    let schema = serde_json::json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "type": "object",
        "properties": {
            "path": {"type": "string", "minLength": 1},
            "options": {"$ref": "#/$defs/options"},
        },
        "required": ["path"],
        "additionalProperties": false,
        "$defs": {
            "options": {
                "type": "object",
                "properties": {"limit": {"type": "integer", "minimum": 1}},
                "required": ["limit"],
                "additionalProperties": false,
            },
        },
    });
    let validator = oc_core::harness::JsonSchemaValidator;
    assert!(
        oc_core::harness::ToolSchemaValidator::validate(
            &validator,
            &schema,
            &serde_json::json!({"path": "a.txt", "options": {"limit": 2}}),
        )
        .is_ok()
    );
    let error = oc_core::harness::ToolSchemaValidator::validate(
        &validator,
        &schema,
        &serde_json::json!({"path": "a.txt", "options": {"limit": 0}}),
    )
    .expect_err("minimum 约束应失败");
    assert!(
        error.contains("schema") && error.contains("/options/limit") && error.contains("minimum"),
        "应报告 schema 路径与约束，实际：{error}"
    );
    let invalid_schema = oc_core::harness::ToolSchemaValidator::validate(
        &validator,
        &serde_json::json!({"type": "not-a-json-schema-type"}),
        &serde_json::json!({}),
    )
    .expect_err("非法 schema 应失败");
    assert!(invalid_schema.contains("schema"), "实际：{invalid_schema}");
}

struct SseStaticTransport {
    chunks: Vec<Result<Bytes, TransportError>>,
}

impl HttpTransport for SseStaticTransport {
    fn send(
        &self,
        _request: TransportRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        let chunks = self.chunks.clone();
        Box::pin(async move {
            let body: ByteStream = Box::pin(futures_util::stream::iter(chunks));
            Ok(TransportResponse {
                status: 200,
                headers: Default::default(),
                body,
            })
        })
    }
}

#[tokio::test]
async fn provider_sse_bridge_handles_crlf_comments_multiline_and_split_chunks() {
    let sse = concat!(
        ": keep-alive\r\n",
        "event: chunk\r\n",
        "data: {\"choices\":[{\"delta\":\r\n",
        "data: {\"content\":\"你\"}}]}\r\n\r\n",
        "data: {\"choices\":[{\"delta\":{\"content\":\"好\"},\"finish_reason\":\"stop\"}]}\n\n",
        "data: [DONE]\n\n",
    );
    let chunks: Vec<Result<Bytes, TransportError>> = sse
        .as_bytes()
        .chunks(7)
        .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
        .collect();
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key"),
        Arc::new(SseStaticTransport { chunks }),
    )
    .expect("创建 OpenAI Chat Provider");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let stream = provider
        .stream(
            ChatRequest {
                model: "test-model".to_owned(),
                messages: vec![ChatMessage::user("你好")],
                tools: Vec::new(),
            },
            cancel_rx,
        )
        .await
        .expect("SSE 流应建立");
    let response = collect_response(stream).await.expect("SSE 流应解析成功");
    assert_eq!(response.content.as_deref(), Some("你好"));
}

#[tokio::test]
async fn recovery_terminates_incomplete_runs_and_is_idempotent() {
    let root = temp_root();
    let (store, _project_path, session_id) = setup_session(&root).await;
    store
        .repositories()
        .run_snapshots
        .save(RunSnapshot::new(
            "run-crash",
            &session_id,
            "turn-crash",
            "awaiting_model",
            2,
            vec![],
            1_000,
        ))
        .await
        .expect("写入未完成快照");

    let service = CoreService::new(store.clone(), AUTH_TOKEN, "0.1.0").expect("创建服务");
    let report = service.recover_turns().await.expect("执行恢复");
    assert_eq!(report.recovered.len(), 1);
    assert_eq!(report.recovered[0].run_id, "run-crash");

    let snapshot = store
        .load_run_snapshot("run-crash")
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert!(snapshot.completed);
    assert_eq!(
        snapshot.failure_reason.as_deref(),
        Some("recovered_after_crash")
    );
    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::TurnFailed
            && event
                .payload
                .get("reason")
                .and_then(serde_json::Value::as_str)
                == Some("recovered_after_crash")
    }));
    let second = service.recover_turns().await.expect("再次恢复");
    assert!(second.recovered.is_empty());
}

#[tokio::test]
async fn tool_result_policy_spills_large_output() {
    let root = temp_root();
    let (store, _project_path, _session_id) = setup_session(&root).await;
    let repos = store.repositories().clone();
    let policy = DefaultToolResultPolicy::new(16, Some(repos.spills.clone()));
    let full_content = "A".repeat(200);
    let output = policy
        .apply(
            "session-1".to_owned(),
            "grep".to_owned(),
            oc_core::harness::ToolOutput {
                content: full_content.clone(),
                is_error: false,
            },
        )
        .await
        .expect("结果治理成功");
    assert!(output.content.contains("spill:"));
    let spill_id = output
        .content
        .split("spill:")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("包含 spill 引用")
        .to_owned();
    let stored = repos
        .spills
        .load(&spill_id)
        .await
        .expect("读取溢出")
        .expect("溢出存在");
    assert_eq!(stored, full_content);
}
