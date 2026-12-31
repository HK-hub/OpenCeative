//! 逻辑 Step 生命周期测试：StepStarted/StepEnded、工具快照与取消结算。

mod common;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatProvider, EventListener, Harness, HarnessSettings,
    HookContext, HookEvent, HookFuture, HookOutcome, HookRegistry, InMemoryToolRegistry,
    MockProvider, RulePolicyEvaluator, StateMachineAgentLoop, Tool, ToolContext, ToolError,
    ToolFuture, ToolOutput, ToolRegistry, default_code_rules,
};
use oc_protocol::{
    ApprovalDecision, ApprovalRisk, EventKind, MessageRole, TurnResultStatus, tools,
};
use serde_json::{Value, json};
use tokio::sync::Notify;

fn harness_driver(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    let harness = Harness::new(
        repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    StateMachineAgentLoop::from_harness(&harness)
}

fn find_step_event(events: &[oc_protocol::Event], kind: EventKind, step: u64) -> usize {
    events
        .iter()
        .position(|event| event.kind == kind && event.payload["step"] == json!(step))
        .expect("存在对应 Step 事件")
}

#[tokio::test]
async fn text_turn_emits_ordered_step_lifecycle_events_with_context_fingerprint() {
    let root = temp_root("oc-step-text");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let driver = harness_driver(&repositories, provider, HarnessSettings::default());
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "解释一下当前项目".to_owned(), rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    let turn_started = events
        .iter()
        .position(|event| event.kind == EventKind::TurnStarted)
        .expect("TurnStarted");
    let step_started = events
        .iter()
        .position(|event| event.kind == EventKind::StepStarted)
        .expect("StepStarted");
    let assistant = events
        .iter()
        .position(|event| event.kind == EventKind::AssistantMessage)
        .expect("AssistantMessage");
    let step_ended = events
        .iter()
        .position(|event| event.kind == EventKind::StepEnded)
        .expect("StepEnded");
    let turn_completed = events
        .iter()
        .position(|event| event.kind == EventKind::TurnCompleted)
        .expect("TurnCompleted");
    assert!(turn_started < step_started);
    assert!(step_started < assistant);
    assert!(assistant < step_ended);
    assert!(step_ended < turn_completed);

    let started = &events[step_started];
    assert_eq!(started.payload["step"], json!(1));
    assert_eq!(started.payload["model"], json!("gpt-4o-mini"));
    let fingerprint = started.payload["prompt_sha256"]
        .as_str()
        .expect("prompt_sha256");
    assert_eq!(fingerprint.len(), 64);
    assert!(fingerprint.chars().all(|ch| ch.is_ascii_hexdigit()));
    assert!(started.payload["system_prompt_chars"].as_u64().unwrap_or(0) > 0);
    assert!(started.payload["message_count"].as_u64().unwrap_or(0) >= 1);
    assert!(started.payload["tool_count"].as_u64().unwrap_or(0) > 0);
    assert_eq!(started.payload["compaction_applied"], json!(false));

    let ended = &events[step_ended];
    assert_eq!(ended.payload["status"], json!("completed"));
    assert_eq!(ended.payload["outcome"], json!("text"));
    assert_eq!(ended.payload["tool_call_count"], json!(0));
    assert!(ended.payload["duration_ms"].is_u64());
}

#[tokio::test]
async fn tool_turn_groups_model_and_tools_into_one_logical_step() {
    let root = temp_root("oc-step-tools");
    let (repositories, session_id) = setup_session(&root).await;
    fs::write(root.join("project").join("notes.txt"), "hello").expect("写文件");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-read", tools::READ_FILE, r#"{"path":"notes.txt"}"#),
        final_response("完成"),
    ]));
    let driver = harness_driver(&repositories, provider, HarnessSettings::default());
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "读笔记".to_owned(), rx)
        .await
        .expect("turn 应完成");

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    let first_start = find_step_event(&events, EventKind::StepStarted, 1);
    let first_end = find_step_event(&events, EventKind::StepEnded, 1);
    let second_start = find_step_event(&events, EventKind::StepStarted, 2);
    let second_end = find_step_event(&events, EventKind::StepEnded, 2);
    let tool_started = events
        .iter()
        .position(|event| event.kind == EventKind::ToolCallStarted)
        .expect("ToolCallStarted");
    let tool_completed = events
        .iter()
        .position(|event| event.kind == EventKind::ToolCallCompleted)
        .expect("ToolCallCompleted");
    assert!(first_start < tool_started);
    assert!(tool_started < tool_completed);
    assert!(tool_completed < first_end);
    assert!(first_end < second_start);
    assert!(second_start < second_end);

    assert_eq!(events[first_end].payload["outcome"], json!("tools"));
    assert_eq!(events[first_end].payload["tool_call_count"], json!(1));
    assert_eq!(events[second_end].payload["outcome"], json!("text"));
    assert_eq!(events[second_end].payload["tool_call_count"], json!(0));
}

struct BlockingTool {
    started: Arc<Notify>,
}

impl Tool for BlockingTool {
    fn name(&self) -> &str {
        "blocking_tool"
    }

    fn description(&self) -> &str {
        "测试用阻塞工具"
    }

    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            self.started.notify_one();
            let mut cancel = context.cancel.clone();
            tokio::select! {
                _ = cancel.changed() => Err(ToolError::Cancelled),
                _ = tokio::time::sleep(Duration::from_secs(30)) => {
                    Ok(ToolOutput::success("late"))
                }
            }
        })
    }
}

#[tokio::test]
async fn cancel_during_tool_execution_settles_missing_tool_result_and_keeps_pairing() {
    let root = temp_root("oc-step-cancel");
    let (repositories, session_id) = setup_session(&root).await;
    let started = Arc::new(Notify::new());
    let registry = InMemoryToolRegistry::builtin_code();
    registry.register(Arc::new(BlockingTool {
        started: Arc::clone(&started),
    }));
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-block", "blocking_tool", "{}"),
        final_response("恢复完成"),
    ]));
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: Arc::clone(&provider) as Arc<dyn ChatProvider>,
        tools: Arc::new(registry) as Arc<dyn ToolRegistry>,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let task_driver = driver.clone();
    let task_session = session_id.clone();
    let task = tokio::spawn(async move {
        task_driver
            .run_turn(&task_session, "执行阻塞工具".to_owned(), cancel_rx)
            .await
    });
    tokio::time::timeout(Duration::from_secs(5), started.notified())
        .await
        .expect("工具应启动");
    cancel_tx.send(true).expect("发送取消");
    let result = tokio::time::timeout(Duration::from_secs(5), task)
        .await
        .expect("取消后 turn 应及时结束")
        .expect("任务可 join")
        .expect("取消以 TurnStartResult 返回");
    assert_eq!(result.status, TurnResultStatus::Cancelled);

    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let assistant = messages
        .iter()
        .find(|message| message.role == MessageRole::Assistant && !message.tool_calls.is_empty())
        .expect("assistant tool call 应持久化");
    assert_eq!(assistant.tool_calls.len(), 1);
    let tool_result = messages
        .iter()
        .find(|message| message.role == MessageRole::Tool)
        .expect("应写入合成工具结果");
    assert_eq!(tool_result.tool_call_id.as_deref(), Some("call-block"));
    assert!(
        tool_result.content.contains("结果未知"),
        "{}",
        tool_result.content
    );

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    assert!(events.iter().any(|event| {
        event.kind == EventKind::ToolCallCompleted
            && event.payload["tool_call_id"] == json!("call-block")
            && event.payload["status"] == json!("outcome_unknown")
    }));
    assert!(events.iter().any(|event| {
        event.kind == EventKind::StepEnded
            && event.payload["status"] == json!("cancelled")
            && event.payload["outcome"] == json!("cancelled")
    }));

    let (_tx, rx) = tokio::sync::watch::channel(false);
    let next = driver
        .run_turn(&session_id, "继续".to_owned(), rx)
        .await
        .expect("后续 turn 应可继续");
    assert_eq!(next.status, TurnResultStatus::Completed);
    let requests = provider.recorded_requests();
    let last = requests.last().expect("存在第二次请求");
    let has_tool_result = last.messages.iter().any(|message| {
        message.tool_call_id.as_deref() == Some("call-block")
            && message.content.iter().any(|part| {
                matches!(
                    part,
                    oc_core::harness::ChatContentPart::Text { text }
                        if text.contains("结果未知")
                )
            })
    });
    assert!(has_tool_result, "下一次请求必须包含配对的 tool_result");
}

struct BlockContextReady;

impl EventListener for BlockContextReady {
    fn name(&self) -> &str {
        "block-context-ready"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = if context.event() == HookEvent::ContextReady {
            HookOutcome::block("测试阻断上下文就绪")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}

#[tokio::test]
async fn context_preparation_failure_does_not_emit_unpaired_step_ended() {
    let root = temp_root("oc-step-context-fail");
    let (repositories, session_id) = setup_session(&root).await;
    let hooks = HookRegistry::empty();
    hooks.register(Arc::new(BlockContextReady));
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: Arc::new(MockProvider::new(vec![final_response("不应调用")]))
            as Arc<dyn ChatProvider>,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()) as Arc<dyn ToolRegistry>,
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(HarnessSettings::default()),
        hooks: Arc::new(hooks),
    });
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "触发上下文阻断".to_owned(), rx)
        .await
        .expect_err("ContextReady 阻断应终止 turn");
    assert_eq!(error.failure_code(), "hook_blocked");

    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events;
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::TurnStarted)
    );
    assert!(
        !events
            .iter()
            .any(|event| event.kind == EventKind::StepStarted),
        "上下文准备失败前不应写 StepStarted"
    );
    assert!(
        !events
            .iter()
            .any(|event| event.kind == EventKind::StepEnded),
        "未写 StepStarted 时禁止写孤立 StepEnded"
    );
}
