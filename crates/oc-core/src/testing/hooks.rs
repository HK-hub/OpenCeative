//! Hook 体系白盒测试：求值顺序、阻断语义与审计计数。

use std::sync::Arc;

use serde_json::json;

use crate::harness::hooks::{HookContext, HookDecision, HookEvent, HookRegistry, RecordingHook};
use crate::harness::telemetry::InMemoryTelemetry;

fn context(event: HookEvent) -> HookContext {
    HookContext {
        event,
        session_id: "s1".to_owned(),
        tool_name: "read_file".to_owned(),
        arguments: json!({"path": "a.txt"}),
        output: None,
    }
}

#[test]
fn empty_registry_always_continues() {
    let registry = HookRegistry::empty();
    assert!(registry.is_empty());
    assert_eq!(
        registry.evaluate(&context(HookEvent::PreToolUse)),
        HookDecision::Continue
    );
}

#[test]
fn first_blocking_hook_short_circuits_with_prefixed_reason() {
    let mut registry = HookRegistry::empty();
    registry.register(Arc::new(RecordingHook::new(
        "first",
        Some(HookEvent::PreToolUse),
        "禁止读取",
    )));
    registry.register(Arc::new(RecordingHook::new("second", None, "")));
    let decision = registry.evaluate(&context(HookEvent::PreToolUse));
    assert_eq!(
        decision,
        HookDecision::Block {
            reason: "[first] 禁止读取".to_owned()
        }
    );
}

#[test]
fn post_hooks_observe_every_event_without_blocking() {
    let mut registry = HookRegistry::empty();
    let hook = Arc::new(RecordingHook::new("observer", None, ""));
    registry.register(hook.clone());
    assert!(
        registry
            .evaluate(&context(HookEvent::PreToolUse))
            .is_continue()
    );
    assert!(
        registry
            .evaluate(&context(HookEvent::PostToolUse))
            .is_continue()
    );
    assert_eq!(
        hook.events(),
        vec![HookEvent::PreToolUse, HookEvent::PostToolUse]
    );
}

#[test]
fn audit_hook_counts_pre_and_post_events() {
    let telemetry = Arc::new(InMemoryTelemetry::new());
    let registry = HookRegistry::builtin(telemetry.clone());
    assert!(
        registry
            .evaluate(&context(HookEvent::PreToolUse))
            .is_continue()
    );
    assert!(
        registry
            .evaluate(&context(HookEvent::PostToolUse))
            .is_continue()
    );
    let snapshot = telemetry.snapshot();
    assert_eq!(snapshot.counter_total("hook.tool.pre"), 1);
    assert_eq!(snapshot.counter_total("hook.tool.post"), 1);
}
