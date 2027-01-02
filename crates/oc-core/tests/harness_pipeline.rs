//! 工具执行管线测试：执行环境 fail-closed、策略/Schema、SSE 与健康检查。

mod common;

use std::fs;
use std::sync::Arc;

use bytes::Bytes;
use common::harness_support::{final_response, tool_response};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ByteStream, CancelToken, ChatMessage, ChatProvider,
    ChatRequest, HarnessSettings, HookRegistry, HttpTransport, InMemoryToolRegistry, MockProvider,
    OpenAiChatConfig, OpenAiChatProvider, PolicyAction, PolicyRule, ProviderFuture,
    RulePolicyEvaluator, StateMachineAgentLoop, TransportError, TransportRequest,
    TransportResponse, collect_response, default_code_rules,
};
use oc_core::{
    ConfigScopeType, ConfigService, ConfigWrite, CoreService, DefaultConfigValidator,
    KEY_EXECUTION_ENVIRONMENT, KEY_EXECUTION_SANDBOX_BACKEND,
};
use oc_protocol::{
    ApprovalDecision, EventKind, HealthResult, MessageRole, RequestId, RpcRequest,
    TurnResultStatus, methods, tools,
};

/// 当前平台上必然不可用的沙箱后端：让 fail-closed 断言与环境无关。
fn impossible_sandbox_backend() -> &'static str {
    if cfg!(target_os = "linux") {
        "windows_appcontainer"
    } else {
        "bubblewrap"
    }
}

fn allow_command_policy() -> RulePolicyEvaluator {
    RulePolicyEvaluator::new(default_code_rules()).with_rule(
        PolicyRule::tool(
            "test:allow_command",
            tools::RUN_COMMAND,
            PolicyAction::Allow,
            "测试允许命令",
        )
        .with_priority(10),
    )
}

#[tokio::test]
async fn sandboxed_config_fails_closed_for_tool_execution() {
    let root = temp_root("opencreative-harness-pipeline");
    let (repositories, session_id) = setup_session(&root).await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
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
    config
        .set(ConfigWrite {
            config_key: KEY_EXECUTION_SANDBOX_BACKEND.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!(impossible_sandbox_backend()),
            expected_version: None,
            actor: "test".to_owned(),
            reason: Some("固定不可用后端以保证 fail closed 可复现".to_owned()),
        })
        .await
        .expect("写入不可用后端");

    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_cmd",
            tools::RUN_COMMAND,
            r#"{"program":"rustc","args":["--version"]}"#,
        ),
        final_response("已处理"),
    ]));
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider as Arc<dyn ChatProvider>,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(allow_command_policy()),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "运行 rustc".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成并返回工具错误");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "已处理");

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("存在工具结果消息");
    assert!(
        tool_message.content.contains("沙箱"),
        "应明确报告沙箱不可用，实际：{}",
        tool_message.content
    );
    let events = repositories
        .events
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
    let root = temp_root("opencreative-harness-pipeline");
    let (repositories, _session_id) = setup_session(&root).await;
    let service =
        CoreService::new(repositories.clone(), TEST_AUTH_TOKEN, "0.1.0").expect("创建服务");
    let mut state = initialized_state(&service).await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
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
    config
        .set(ConfigWrite {
            config_key: KEY_EXECUTION_SANDBOX_BACKEND.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!(impossible_sandbox_backend()),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入不可用后端");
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
    let root = temp_root("opencreative-harness-pipeline");
    let (repositories, session_id) = setup_session(&root).await;
    fs::write(root.join("project").join("hello.txt"), "你好，世界").expect("写入测试文件");

    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_read", tools::READ_FILE, r#"{"path":"hello.txt"}"#),
        final_response("策略拒绝"),
    ]));
    let deny_policy = RulePolicyEvaluator::new(default_code_rules()).with_rule(
        PolicyRule::tool(
            "test:deny_read",
            tools::READ_FILE,
            PolicyAction::Deny,
            "测试拒绝读取",
        )
        .with_priority(10),
    );
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider as Arc<dyn ChatProvider>,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(deny_policy),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取文件".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let tool_message = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("工具消息");
    assert!(tool_message.content.contains("策略禁止"));
    let events = repositories
        .events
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
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider as Arc<dyn ChatProvider>,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读取文件".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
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
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: None,
                reasoning_effort: None,
            },
            cancel_rx,
        )
        .await
        .expect("SSE 流应建立");
    let response = collect_response(stream).await.expect("SSE 流应解析成功");
    assert_eq!(response.content.as_deref(), Some("你好"));
}
