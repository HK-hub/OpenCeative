//! Agent Loop 模型/工具闭环测试：读取、拒绝写入与事件持久化。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, HarnessSettings, HookRegistry,
    InMemoryToolRegistry, RulePolicyEvaluator, StateMachineAgentLoop, default_code_rules,
};
use oc_protocol::{ApprovalDecision, EventKind, MessageRole, TurnResultStatus, tools};

#[tokio::test]
async fn driver_runs_read_tool_loop_and_persists_messages_and_events() {
    let root = temp_root("opencreative-harness-flow");
    let (repositories, session_id) = setup_session(&root).await;
    fs::write(root.join("project").join("hello.txt"), "你好，世界").expect("写入测试文件");

    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response("call_1", tools::READ_FILE, r#"{"path":"hello.txt"}"#),
        final_response("已读取文件"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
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

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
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

    let events = repositories
        .events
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
    let root = temp_root("opencreative-harness-flow");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(oc_core::harness::MockProvider::new(vec![
        tool_response(
            "call_write",
            tools::WRITE_FILE,
            r#"{"path":"denied.txt","content":"nope"}"#,
        ),
        final_response("写入已被拒绝"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: provider_dyn,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Deny)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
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

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    let kinds: Vec<EventKind> = events.events.iter().map(|event| event.kind).collect();
    assert!(kinds.contains(&EventKind::ApprovalRequested));
    assert!(kinds.contains(&EventKind::ApprovalResolved));
}
