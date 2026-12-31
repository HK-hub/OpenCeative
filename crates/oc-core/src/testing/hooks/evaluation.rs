//! Hook 求值、聚合、事件覆盖、审计与作用域测试。

use std::sync::Arc;

use crate::harness::hooks::{
    HookEvent, HookOutcome, HookPayload, HookRegistry, HookScope, HookVerdict, NamedHookOutcome,
    RecordingHook, StopOutcome, UserPromptPayload, merge_outcomes,
};
use crate::harness::telemetry::InMemoryTelemetry;

use super::support::{context, session_for_scope_test};

#[test]
fn for_session_populates_complete_hook_scope() {
    let session = session_for_scope_test();
    let provider = crate::harness::provider::MockProvider::new(Vec::new());
    let scope = HookScope::for_session(
        &session,
        &provider,
        "run-1",
        "turn-1",
        std::path::Path::new("/workspace"),
        Some("model-x"),
    );
    assert_eq!(scope.session_id(), "s1");
    assert_eq!(scope.run_id(), "run-1");
    assert_eq!(scope.turn_id(), "turn-1");
    assert_eq!(scope.cwd(), "/workspace");
    assert_eq!(scope.mode(), Some("code"));
    assert_eq!(scope.agent_profile(), Some("review"));
    assert_eq!(scope.model(), Some("model-x"));
    assert_eq!(scope.provider(), Some("mock"));
    assert_eq!(scope.protocol(), None);

    let empty = HookScope::for_session(
        &session,
        &provider,
        "",
        "",
        std::path::Path::new("/workspace"),
        Some(""),
    );
    assert_eq!(empty.model(), None, "空模型不得写入作用域");
}

#[tokio::test]
async fn empty_registry_always_continues() {
    let registry = HookRegistry::empty();
    assert!(registry.is_empty());
    let outcome = registry
        .evaluate_async(&context(HookEvent::PreToolUse))
        .await;
    assert_eq!(outcome, HookOutcome::continue_());
}

#[tokio::test]
async fn first_blocking_hook_short_circuits_with_prefixed_reason() {
    let registry = HookRegistry::empty();
    registry.register(Arc::new(RecordingHook::new(
        "first",
        Some(HookEvent::PreToolUse),
        "禁止读取",
    )));
    registry.register(Arc::new(RecordingHook::new("second", None, "")));
    let outcome = registry
        .evaluate_async(&context(HookEvent::PreToolUse))
        .await;
    assert_eq!(
        outcome.block_reason(),
        Some("[first] 禁止读取"),
        "首个阻断结果应按注册顺序胜出"
    );
}

#[tokio::test]
async fn hooks_observe_every_event_without_blocking() {
    let registry = HookRegistry::empty();
    let hook = Arc::new(RecordingHook::new("observer", None, ""));
    registry.register(hook.clone());
    for event in HookEvent::ALL {
        assert!(registry.evaluate_async(&context(event)).await.is_continue());
    }
    assert_eq!(hook.events(), HookEvent::ALL.to_vec());
}

#[tokio::test]
async fn inject_contexts_merge_in_registration_order_and_skip_blank() {
    let registry = HookRegistry::empty();
    registry.register(Arc::new(
        RecordingHook::new("first", None, "")
            .with_injection(HookEvent::UserPromptSubmit, "上下文一"),
    ));
    registry.register(Arc::new(
        RecordingHook::new("blank", None, "").with_injection(HookEvent::UserPromptSubmit, "   "),
    ));
    registry.register(Arc::new(
        RecordingHook::new("second", None, "")
            .with_injection(HookEvent::UserPromptSubmit, "上下文二"),
    ));
    let outcome = registry
        .evaluate_async(&context(HookEvent::UserPromptSubmit))
        .await;
    assert_eq!(
        outcome.context_text().as_deref(),
        Some("[first]\n上下文一\n\n[second]\n上下文二")
    );
}

#[test]
fn merge_outcomes_prioritizes_block_over_retry_over_allow() {
    let retry_and_allow = merge_outcomes(vec![
        NamedHookOutcome {
            name: "retry".to_owned(),
            outcome: HookOutcome::retry("需要重试"),
        },
        NamedHookOutcome {
            name: "allow".to_owned(),
            outcome: HookOutcome::allow(),
        },
    ]);
    assert_eq!(
        retry_and_allow.retry_reason(),
        Some("需要重试"),
        "retry 优先于 Allow 保留并单独结算"
    );
    assert_eq!(retry_and_allow.verdict(), &HookVerdict::Allow);
    assert!(!retry_and_allow.is_blocked());

    let blocked = merge_outcomes(vec![
        NamedHookOutcome {
            name: "retry".to_owned(),
            outcome: HookOutcome::retry("需要重试"),
        },
        NamedHookOutcome {
            name: "blocker".to_owned(),
            outcome: HookOutcome::block("禁止"),
        },
    ]);
    assert!(blocked.is_blocked(), "Block 应优先于 retry");
    assert_eq!(blocked.block_reason(), Some("[blocker] 禁止"));
    assert_eq!(
        blocked.retry_reason(),
        Some("需要重试"),
        "Block 胜出时保留 retry 信息供诊断"
    );
}

#[test]
fn merge_outcomes_keeps_first_retry_reason() {
    let merged = merge_outcomes(vec![
        NamedHookOutcome {
            name: "first".to_owned(),
            outcome: HookOutcome::retry("首个"),
        },
        NamedHookOutcome {
            name: "second".to_owned(),
            outcome: HookOutcome::retry("第二个"),
        },
    ]);
    assert_eq!(
        merged.retry_reason(),
        Some("首个"),
        "多个 retry 取首个非空原因"
    );
}

#[tokio::test]
async fn cloned_registry_shares_runtime_registrations() {
    let registry = HookRegistry::empty();
    let clone = registry.clone();
    clone.register(Arc::new(RecordingHook::new(
        "late",
        Some(HookEvent::Stop),
        "继续完善",
    )));
    assert!(!registry.is_empty());
    let outcome = registry.evaluate_async(&context(HookEvent::Stop)).await;
    assert_eq!(outcome.block_reason(), Some("[late] 继续完善"));
}

#[tokio::test]
async fn audit_hook_counts_observed_events() {
    let telemetry = Arc::new(InMemoryTelemetry::new());
    let registry = HookRegistry::builtin(telemetry.clone());
    for event in [
        HookEvent::UserPromptSubmit,
        HookEvent::PreToolUse,
        HookEvent::PostToolUse,
        HookEvent::Stop,
        HookEvent::PreCompact,
        HookEvent::PostCompact,
    ] {
        assert!(registry.evaluate_async(&context(event)).await.is_continue());
    }
    let snapshot = telemetry.snapshot();
    assert_eq!(snapshot.counter_total("hook.prompt.submit"), 1);
    assert_eq!(snapshot.counter_total("hook.tool.pre"), 1);
    assert_eq!(snapshot.counter_total("hook.tool.post"), 1);
    assert_eq!(snapshot.counter_total("hook.stop"), 1);
    assert_eq!(snapshot.counter_total("hook.compact.pre"), 1);
    assert_eq!(snapshot.counter_total("hook.compact.post"), 1);
}

#[tokio::test]
async fn contexts_expose_typed_payload_and_scope_accessors() {
    let prompt = context(HookEvent::UserPromptSubmit);
    assert_eq!(prompt.scope().session_id(), "s1");
    assert_eq!(prompt.scope().run_id(), "run-1");
    assert_eq!(prompt.scope().turn_id(), "turn-1");
    assert_eq!(prompt.scope().cwd(), "/workspace");
    assert_eq!(
        prompt.payload(),
        &HookPayload::UserPrompt(UserPromptPayload {
            prompt: "检查项目".to_owned(),
            attachment_count: 0,
        })
    );
    let post = context(HookEvent::PostToolUse);
    assert_eq!(post.tool_name(), Some("read_file"));
    let stop = context(HookEvent::Stop);
    assert_eq!(stop.tool_name(), None);
    let payload = stop.stop_payload().expect("Stop 负载");
    assert_eq!(payload.outcome, StopOutcome::Completed);
    assert!(!payload.stop_hook_active);
}
