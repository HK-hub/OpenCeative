//! s20 生命周期 Hook 集成测试：UserPromptSubmit 阻断/注入、Stop 续跑/上限、
//! 失败观察与共享注册表在注入 turn 中的生效。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{StopProbe, final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::harness::provider::ChatRole;
use oc_core::harness::{
    AutoApprovalGateway, BackgroundStartRequest, ChatProvider, Harness, HarnessSettings, HookEvent,
    MockProvider, NativeExecutionEnvironment, RecordingHook, StateMachineAgentLoop, StopOutcome,
};
use oc_protocol::{ApprovalDecision, tools};

const WAIT_ATTEMPTS: usize = 400;
const WAIT_INTERVAL: Duration = Duration::from_millis(10);
const INJECTED_CONTEXT: &str = "额外上下文：必须检查测试";
const STOP_FEEDBACK_REASON: &str = "请确认测试通过";

#[cfg(windows)]
fn echo_command() -> (String, Vec<String>) {
    (
        "cmd".to_owned(),
        vec!["/C".to_owned(), "echo shared-hooks".to_owned()],
    )
}

#[cfg(not(windows))]
fn echo_command() -> (String, Vec<String>) {
    (
        "/bin/sh".to_owned(),
        vec!["-c".to_owned(), "echo shared-hooks".to_owned()],
    )
}

fn harness(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    settings: HarnessSettings,
) -> Harness {
    Harness::new(
        repositories,
        provider as Arc<dyn ChatProvider>,
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness")
}

fn has_system_message(request: &oc_core::harness::ChatRequest, needle: &str) -> bool {
    request.messages.iter().any(|message| {
        message.role == ChatRole::System
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains(needle))
    })
}

#[tokio::test]
async fn user_prompt_submit_block_rejects_without_persisting_turn() {
    let root = temp_root("oc-s20-prompt-block");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());
    harness.hooks.register(Arc::new(RecordingHook::new(
        "guard",
        Some(HookEvent::UserPromptSubmit),
        "禁止该提示",
    )));
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let error = driver
        .run_turn(&session_id, "危险请求".to_owned(), cancel_rx)
        .await
        .expect_err("UserPromptSubmit 阻断必须拒绝 turn");
    assert_eq!(error.failure_code(), "hook_blocked");
    assert!(error.to_string().contains("[guard] 禁止该提示"), "{error}");
    assert!(provider.recorded_requests().is_empty());
    assert!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息")
            .is_empty()
    );
    let event_kinds: Vec<oc_protocol::EventKind> = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件")
        .events
        .into_iter()
        .map(|event| event.kind)
        .collect();
    assert!(!event_kinds.contains(&oc_protocol::EventKind::TurnStarted));
    assert!(!event_kinds.contains(&oc_protocol::EventKind::TurnFailed));
}

#[tokio::test]
async fn user_prompt_submit_inject_applies_to_every_model_step() {
    let root = temp_root("oc-s20-prompt-inject");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_todo",
            tools::TODO_WRITE,
            r#"{"items":[{"content":"检查"}]}"#,
        ),
        final_response("完成"),
    ]));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());
    harness.hooks.register(Arc::new(
        RecordingHook::new("injector", None, "")
            .with_injection(HookEvent::UserPromptSubmit, INJECTED_CONTEXT),
    ));
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let result = driver
        .run_turn(&session_id, "请检查项目".to_owned(), cancel_rx)
        .await
        .expect("turn 应完成");
    assert_eq!(result.model_calls, 2);
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    for request in &requests {
        assert!(
            has_system_message(request, "Harness Hook Context"),
            "每个模型步都应包含 Hook 上下文段落"
        );
        assert!(
            has_system_message(request, INJECTED_CONTEXT),
            "每个模型步都应包含 UserPromptSubmit 注入上下文"
        );
    }
    assert!(requests[1].messages.iter().any(|message| {
        message.role == ChatRole::Tool
            && message
                .content
                .as_deref()
                .is_some_and(|content| content.contains("已更新待办事项"))
    }));
}

#[tokio::test]
async fn stop_hook_feedback_continues_turn_once_with_active_flag() {
    let root = temp_root("oc-s20-stop-feedback");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一版"),
        final_response("第二版"),
    ]));
    let harness = harness(&repositories, provider.clone(), HarnessSettings::default());
    let stop_probe = Arc::new(StopProbe::blocking_first());
    harness.hooks.register(stop_probe.clone());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let result = driver
        .run_turn(&session_id, "完成任务".to_owned(), cancel_rx)
        .await
        .expect("Stop 反馈续跑后应完成");
    assert_eq!(result.final_response, "第二版");
    assert_eq!(result.model_calls, 2);
    assert_eq!(
        stop_probe.seen(),
        vec![
            (StopOutcome::Completed, false, Some("第一版".to_owned())),
            (StopOutcome::Completed, true, Some("第二版".to_owned())),
        ]
    );
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1].messages.iter().any(|message| {
            message.role == ChatRole::User
                && message.content.as_deref().is_some_and(|content| {
                    content.contains("<stop-hook-feedback attempt=\"1\">")
                        && content.contains(STOP_FEEDBACK_REASON)
                })
        }),
        "续跑模型请求应包含 Stop 反馈消息"
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(messages.iter().any(|message| {
        message.role == oc_protocol::MessageRole::User
            && message.content.contains("Stop Hook 要求继续完善")
    }));
}

#[tokio::test]
async fn stop_hook_block_cap_stops_continuations() {
    let root = temp_root("oc-s20-stop-cap");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一次"),
        final_response("第二次"),
    ]));
    let settings = HarnessSettings {
        stop_hook_block_cap: 1,
        ..HarnessSettings::default()
    };
    let harness = harness(&repositories, provider.clone(), settings);
    let hook = Arc::new(RecordingHook::new(
        "always-block",
        Some(HookEvent::Stop),
        "继续完善",
    ));
    harness.hooks.register(hook.clone());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let result = driver
        .run_turn(&session_id, "完成任务".to_owned(), cancel_rx)
        .await
        .expect("达到上限后应正常完成");
    assert_eq!(result.final_response, "第二次");
    assert_eq!(result.model_calls, 2);
    let stop_events: Vec<HookEvent> = hook
        .events()
        .into_iter()
        .filter(|event| *event == HookEvent::Stop)
        .collect();
    assert_eq!(
        stop_events,
        vec![HookEvent::Stop, HookEvent::Stop],
        "Stop Hook 应在初次结束与续跑结束各观察一次"
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let feedback_count = messages
        .iter()
        .filter(|message| message.content.contains("<stop-hook-feedback"))
        .count();
    assert_eq!(feedback_count, 1, "cap=1 只允许一次反馈续跑");
}

#[tokio::test]
async fn failed_turn_observes_stop_hook_without_continuing() {
    let root = temp_root("oc-s20-stop-failed");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let harness = harness(&repositories, provider, HarnessSettings::default());
    let stop_probe = Arc::new(StopProbe::observe());
    harness.hooks.register(stop_probe.clone());
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);

    let error = driver
        .run_turn(&session_id, "触发模型错误".to_owned(), cancel_rx)
        .await
        .expect_err("响应耗尽应失败");
    assert_eq!(error.failure_code(), "provider_protocol_error");
    assert_eq!(
        stop_probe.seen(),
        vec![(StopOutcome::Failed, false, None)],
        "失败 turn 仅观察 Stop Hook，不触发续跑"
    );
}

#[tokio::test]
async fn harness_hooks_are_shared_with_background_injected_turn() {
    let root = temp_root("oc-s20-shared-hooks");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("后台已完成")]));
    let harness = harness(&repositories, provider, HarnessSettings::default());
    let stop_probe = Arc::new(StopProbe::observe());
    harness.hooks.register(stop_probe.clone());
    let (program, args) = echo_command();
    let snapshot = harness
        .background
        .start(
            Arc::new(NativeExecutionEnvironment),
            BackgroundStartRequest {
                session_id: session_id.clone(),
                program,
                args,
                cwd: std::env::current_dir().expect("当前目录"),
            },
        )
        .await
        .expect("启动后台任务");
    assert!(!snapshot.id.is_empty());

    for _ in 0..WAIT_ATTEMPTS {
        let messages = repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("读取消息");
        let replied = messages.iter().any(|message| {
            message.role == oc_protocol::MessageRole::Assistant && message.content == "后台已完成"
        });
        if replied && !stop_probe.seen().is_empty() {
            break;
        }
        tokio::time::sleep(WAIT_INTERVAL).await;
    }
    let seen = stop_probe.seen();
    assert!(
        seen.iter()
            .any(|(outcome, active, _)| { *outcome == StopOutcome::Completed && !*active }),
        "后台注入 turn 应使用 Harness 共享 Hook 注册表，实际：{seen:?}"
    );
}
