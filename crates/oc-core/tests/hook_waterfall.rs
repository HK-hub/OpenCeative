//! AgentLoop Hook 瀑布测试：PreStep、RequestFinish、Step 观察与有界重试。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, ChatRequest, ChatRole, EventListener, Harness,
    HarnessSettings, HookCommandConfig, HookContext, HookEvent, HookFuture, HookOutcome,
    HooksSettings, MockProvider, RecordingHook, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, EventKind, MessageRole};

#[derive(Default)]
struct RetryOnFirst {
    calls: AtomicUsize,
}

impl EventListener for RetryOnFirst {
    fn name(&self) -> &str {
        "retry-once"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = if context.event() == HookEvent::RequestFinish
            && self.calls.fetch_add(1, Ordering::SeqCst) == 0
        {
            HookOutcome::retry("第一次响应需要重试")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}

struct RetryCounter;

impl EventListener for RetryCounter {
    fn name(&self) -> &str {
        "retry-counter"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = if context.event() == HookEvent::RequestFinish {
            HookOutcome::retry("总是重试")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}

fn driver_with_hook(
    repositories: &oc_core::Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
    listener: Arc<dyn EventListener>,
) -> StateMachineAgentLoop {
    let harness = Harness::new(
        repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.hooks.register(listener);
    StateMachineAgentLoop::from_harness(&harness)
}

fn system_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text().map(|text| text.to_owned()))
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn pre_step_injects_context_and_step_hooks_observe_lifecycle() {
    let root = temp_root("oc-hook-pre-step");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let observer = Arc::new(
        RecordingHook::new("step-observer", None, "")
            .with_injection(HookEvent::PreStep, "PRE-STEP-INJECTED"),
    );
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        observer.clone(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect("turn 应完成");

    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("请求");
    assert!(
        system_text(&request).contains("PRE-STEP-INJECTED"),
        "PreStep 注入应进入本步系统提示词"
    );
    let events = observer.events();
    assert!(events.contains(&HookEvent::PreStep));
    assert!(events.contains(&HookEvent::StepStarted));
    assert!(events.contains(&HookEvent::StepEnded));
}

#[tokio::test]
async fn pre_step_block_stops_before_model_and_step_events() {
    let root = temp_root("oc-hook-pre-step-block");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("不应调用")]));
    let blocker = Arc::new(RecordingHook::new(
        "pre-block",
        Some(HookEvent::PreStep),
        "禁止本步",
    ));
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        blocker,
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect_err("PreStep 阻断应终止 turn");
    assert_eq!(error.failure_code(), "hook_blocked");
    assert!(provider.recorded_requests().is_empty());
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("事件")
        .events;
    assert!(
        !events
            .iter()
            .any(|event| { matches!(event.kind, EventKind::StepStarted | EventKind::StepEnded) })
    );
}

#[tokio::test]
async fn request_finish_retries_same_step_and_persists_only_final_response() {
    let root = temp_root("oc-hook-finish-retry");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一次"),
        final_response("重试成功"),
    ]));
    let observer = Arc::new(RecordingHook::new("step-observer", None, ""));
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.hooks.register(observer.clone());
    harness.hooks.register(Arc::new(RetryOnFirst::default()));
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect("重试后成功");
    assert_eq!(result.final_response, "重试成功");
    assert_eq!(provider.recorded_requests().len(), 2);
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    let assistants: Vec<_> = messages
        .iter()
        .filter(|message| message.role == MessageRole::Assistant)
        .collect();
    assert_eq!(assistants.len(), 1);
    assert_eq!(assistants[0].content, "重试成功");
    let events = observer.events();
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == HookEvent::StepStarted)
            .count(),
        1,
        "同一逻辑 Step 只触发一次 StepStarted 观察"
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| **event == HookEvent::StepEnded)
            .count(),
        1
    );
}

#[tokio::test]
async fn request_finish_retry_limit_fails_closed() {
    let root = temp_root("oc-hook-finish-limit");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一次"),
        final_response("第二次"),
        final_response("不应到达"),
    ]));
    let mut settings = HarnessSettings::default();
    settings.hooks.request_finish_max_retries = 1;
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        settings,
        Arc::new(RetryCounter),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect_err("无限重试必须 fail closed");
    assert_eq!(error.failure_code(), "hook_retry_exhausted");
    assert_eq!(provider.recorded_requests().len(), 2);
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert!(
        !messages
            .iter()
            .any(|message| message.role == MessageRole::Assistant),
        "重试耗尽不得写入助手消息"
    );
}

#[tokio::test]
async fn request_finish_updates_output_and_block_stops_turn() {
    let root = temp_root("oc-hook-finish-output");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("原始答复")]));
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        Arc::new(
            RecordingHook::new("rewrite", None, "")
                .with_updated_output(HookEvent::RequestFinish, "改写后的答复"),
        ),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect("改写后 turn 完成");
    assert_eq!(result.final_response, "改写后的答复");
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert!(messages.iter().any(|message| {
        message.role == MessageRole::Assistant && message.content == "改写后的答复"
    }));

    let root = temp_root("oc-hook-finish-block");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("不应持久化")]));
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
        Arc::new(RecordingHook::new(
            "finish-block",
            Some(HookEvent::RequestFinish),
            "拒绝响应",
        )),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect_err("RequestFinish 阻断应终止 turn");
    assert_eq!(error.failure_code(), "hook_blocked");
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert!(
        !messages
            .iter()
            .any(|message| message.role == MessageRole::Assistant)
    );
}

fn json_command(payload: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![
            "powershell".to_owned(),
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            format!("Write-Output '{}'", payload.replace('\'', "''")),
        ]
    }
    #[cfg(not(windows))]
    {
        vec![
            "sh".to_owned(),
            "-c".to_owned(),
            format!("printf '%s' '{}'", payload.replace('\'', "'\\''")),
        ]
    }
}

#[tokio::test]
async fn command_hook_retry_decision_is_bounded() {
    let root = temp_root("oc-hook-command-retry");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一次"),
        final_response("第二次"),
        final_response("不应到达"),
    ]));
    let settings = HarnessSettings {
        hooks: HooksSettings {
            commands: vec![HookCommandConfig {
                id: "retry-finish".to_owned(),
                enabled: true,
                events: vec![HookEvent::RequestFinish.as_str().to_owned()],
                command: json_command(r#"{"decision":"retry","reason":"命令Hook重试"}"#),
                ..HookCommandConfig::default()
            }],
            request_finish_max_retries: 1,
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let driver = driver_with_hook(
        &repositories,
        Arc::clone(&provider),
        settings,
        Arc::new(RecordingHook::new("observe", None, "")),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "执行".to_owned(), rx)
        .await
        .expect_err("命令 Hook 重试达到上限应 fail closed");
    assert_eq!(error.failure_code(), "hook_retry_exhausted");
    assert_eq!(provider.recorded_requests().len(), 2);
}
