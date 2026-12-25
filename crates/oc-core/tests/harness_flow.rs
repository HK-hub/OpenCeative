//! 验证 Agent Driver 的模型/工具/审批闭环以及 turn/approval RPC。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use oc_core::harness::{
    AgentDriver, AutoApprovalGateway, ChatProvider, ChatResponse, HarnessSettings,
    InMemoryToolRegistry, PolicyEngine, ProviderToolCall,
};
use oc_core::{ConnectionState, CoreService, Store};
use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, ClientInfo,
    CreateSessionParams, EventKind, InitializeParams, MessageRole, PROTOCOL_VERSION, RequestId,
    RpcRequest, SessionCompactParams, SessionCompactResult, TurnResultStatus, TurnStartParams,
    TurnStartResult, capabilities, methods, tools,
};

fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "opencreative-harness-test-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&root).expect("临时目录");
    root
}

async fn setup_session(root: &std::path::Path) -> (Store, String) {
    let project_path = root.join("project");
    fs::create_dir_all(&project_path).expect("项目目录");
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
            title: "harness".to_owned(),
            cwd: None,
            worktree: None,
        })
        .await
        .expect("创建会话");
    (store, session.id)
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

#[tokio::test]
async fn driver_runs_read_tool_loop_and_persists_messages_and_events() {
    let root = temp_root();
    fs::create_dir_all(root.join("project")).expect("项目目录");
    fs::write(root.join("project").join("hello.txt"), "你好，世界").expect("写入测试文件");
    let (store, session_id) = setup_session(&root).await;

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response("call_1", tools::READ_FILE, r#"{"path":"hello.txt"}"#),
        final_response("已读取文件"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = AgentDriver::new(
        store.clone(),
        provider_dyn,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        Arc::new(PolicyEngine::default_code()),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        Arc::new(HarnessSettings::default()),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let result = driver
        .run_turn(&session_id, "读取 hello.txt".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "已读取文件");
    assert_eq!(result.model_calls, 2);

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[0]
            .tools
            .iter()
            .any(|definition| definition.name == tools::READ_FILE)
    );
    assert!(requests[1].messages.iter().any(|message| {
        message.tool_call_id.as_deref() == Some("call_1")
            && message.content.as_deref() == Some("你好，世界")
    }));

    let messages = store.list_messages(&session_id).await.expect("读取消息");
    let roles: Vec<MessageRole> = messages.iter().map(|message| message.role).collect();
    assert_eq!(
        roles,
        vec![
            MessageRole::User,
            MessageRole::Assistant,
            MessageRole::Tool,
            MessageRole::Assistant,
        ]
    );
    assert_eq!(messages[1].tool_calls[0].id, "call_1");
    assert_eq!(messages[2].tool_call_id.as_deref(), Some("call_1"));
    assert_eq!(messages[2].content, "你好，世界");

    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let kinds: Vec<EventKind> = events.events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&EventKind::TurnStarted));
    assert!(kinds.contains(&EventKind::ToolCallStarted));
    assert!(kinds.contains(&EventKind::ToolCallCompleted));
    assert!(kinds.contains(&EventKind::AssistantMessage));
    assert!(kinds.contains(&EventKind::TurnCompleted));
}

#[tokio::test]
async fn driver_records_denied_write_without_touching_filesystem() {
    let root = temp_root();
    let (store, session_id) = setup_session(&root).await;
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"denied.txt","content":"nope"}"#,
        ),
        final_response("写入已被拒绝"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = AgentDriver::new(
        store.clone(),
        provider_dyn,
        Arc::new(InMemoryToolRegistry::builtin_code()),
        Arc::new(PolicyEngine::default_code()),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Deny)),
        Arc::new(HarnessSettings::default()),
    );
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let result = driver
        .run_turn(&session_id, "写入 denied.txt".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.final_response, "写入已被拒绝");
    assert!(!root.join("project").join("denied.txt").exists());

    let requests = provider.recorded_requests();
    assert!(requests[1].messages.iter().any(|message| {
        message.role == oc_core::harness::provider::ChatRole::Tool
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains("拒绝"))
    }));

    let events = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let kinds: Vec<EventKind> = events.events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&EventKind::ApprovalRequested));
    assert!(kinds.contains(&EventKind::ApprovalResolved));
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
                        name: "test-client".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: vec![
                        capabilities::AGENT_TURN.to_owned(),
                        capabilities::TOOL_APPROVAL.to_owned(),
                    ],
                    auth_token: "secret-token".to_owned(),
                },
            )
            .expect("初始化请求"),
        )
        .await;
    assert!(response.error.is_none(), "initialize 应成功");
    state
}

#[tokio::test]
async fn rpc_turn_waits_for_approval_response_then_writes_file() {
    let root = temp_root();
    let (store, session_id) = setup_session(&root).await;
    let claim = store
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"approved.txt","content":"ok"}"#,
        ),
        final_response("写入完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let service = CoreService::with_provider(
        store.clone(),
        "secret-token".to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
    )
    .expect("CoreService 配置");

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
                prompt: "创建 approved.txt".to_owned(),
            },
        )
        .expect("turn 请求");
        turn_service.handle(&mut turn_state, request).await
    });

    let approval_id = {
        let mut found = None;
        for _ in 0..200 {
            let events = store
                .list_events(&session_id, 0, 100)
                .await
                .expect("读取事件");
            if let Some(event) = events
                .events
                .iter()
                .find(|event| event.kind == EventKind::ApprovalRequested)
            {
                found = event
                    .payload
                    .get("approval_id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        found.expect("turn 应发出审批请求")
    };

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
            .expect("审批请求"),
        )
        .await;
    let approval: ApprovalRespondResult =
        serde_json::from_value(approval_response.result.expect("approval.respond 应成功"))
            .expect("审批结果");
    assert!(approval.resolved);

    let turn_response = tokio::time::timeout(Duration::from_secs(3), turn_task)
        .await
        .expect("turn 不能超时")
        .expect("turn 任务可 join");
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("turn 结果");
    assert_eq!(turn_result.status, TurnResultStatus::Completed);
    assert_eq!(turn_result.final_response, "写入完成");
    assert_eq!(
        fs::read_to_string(root.join("project").join("approved.txt")).expect("读取写入文件"),
        "ok"
    );
}

#[tokio::test]
async fn rpc_compact_summarizes_old_messages_and_projects_context_for_next_turn() {
    let root = temp_root();
    let (store, session_id) = setup_session(&root).await;
    let claim = store
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let long_old = "旧".repeat(200);
    store
        .append_message(
            &session_id,
            MessageRole::User,
            format!("旧问题：{long_old}"),
            Vec::new(),
            None,
        )
        .await
        .expect("写入旧用户消息");
    store
        .append_message(
            &session_id,
            MessageRole::Assistant,
            format!("旧回答：{long_old}"),
            Vec::new(),
            None,
        )
        .await
        .expect("写入旧助手消息");
    let kept_user = store
        .append_message(
            &session_id,
            MessageRole::User,
            "保留消息三".to_owned(),
            Vec::new(),
            None,
        )
        .await
        .expect("写入保留用户消息");
    store
        .append_message(
            &session_id,
            MessageRole::Assistant,
            "保留消息四".to_owned(),
            Vec::new(),
            None,
        )
        .await
        .expect("写入保留助手消息");

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        final_response("历史摘要"),
        final_response("继续完成"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let settings = HarnessSettings {
        auto_compact: false,
        context_window_tokens: 1_000,
        reserve_tokens: 100,
        keep_recent_tokens: 20,
        max_compaction_input_chars: 8_000,
        ..HarnessSettings::default()
    };
    let service = CoreService::with_provider_and_settings(
        store.clone(),
        "secret-token".to_owned(),
        "0.1.0".to_owned(),
        provider_dyn,
        settings,
    )
    .expect("CoreService 配置");
    let mut state = initialized_state(&service).await;

    let compact_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::SESSION_COMPACT,
                &SessionCompactParams {
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    instructions: Some("保留任务目标".to_owned()),
                },
            )
            .expect("压缩请求"),
        )
        .await;
    let compacted: SessionCompactResult =
        serde_json::from_value(compact_response.result.expect("session.compact 应成功"))
            .expect("压缩结果");
    assert!(compacted.compacted);
    assert_eq!(compacted.summary, "历史摘要");
    assert_eq!(
        compacted.first_kept_message_id.as_deref(),
        Some(kept_user.id.as_str())
    );
    assert!(compacted.tokens_before > 0);

    let raw_messages = store.list_messages(&session_id).await.expect("读取消息");
    assert_eq!(raw_messages.len(), 4);
    assert_eq!(
        store
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .map(|compaction| compaction.summary),
        Some("历史摘要".to_owned())
    );
    let events_after_compact = store
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(
        events_after_compact
            .events
            .iter()
            .any(|event| event.kind == EventKind::ContextCompacted)
    );

    let turn_response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::TURN_START,
                &TurnStartParams {
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "继续".to_owned(),
                },
            )
            .expect("turn 请求"),
        )
        .await;
    let turn_result: TurnStartResult =
        serde_json::from_value(turn_response.result.expect("turn.start 应成功"))
            .expect("turn 结果");
    assert_eq!(turn_result.final_response, "继续完成");

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].tools.is_empty(), "摘要请求不应携带工具声明");
    let projected = &requests[1].messages;
    assert!(projected.iter().any(|message| {
        message
            .content
            .as_deref()
            .is_some_and(|content| content.contains("历史摘要"))
    }));
    assert!(
        projected
            .iter()
            .any(|message| { message.content.as_deref() == Some("保留消息三") })
    );
    assert!(!projected.iter().any(|message| {
        message
            .content
            .as_deref()
            .is_some_and(|content| content.contains("旧问题"))
    }));
}
