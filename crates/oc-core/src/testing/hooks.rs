//! Hook 体系白盒测试：求值顺序、阻断/注入语义、共享注册与审计计数。

use std::sync::Arc;

use serde_json::json;

use crate::harness::hooks::{
    HookContext, HookDecision, HookEvent, HookPayload, HookRegistry, HookScope, RecordingHook,
    StopOutcome,
};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};
use crate::harness::telemetry::InMemoryTelemetry;

fn scope() -> HookScope {
    HookScope::new("s1", "run-1", "turn-1", "/workspace")
}

fn context(event: HookEvent) -> HookContext {
    match event {
        HookEvent::SessionStart => HookContext::session_start(scope(), "start"),
        HookEvent::SessionEnd => HookContext::session_end(scope(), "end"),
        HookEvent::SubagentStart => {
            HookContext::subagent_start(scope(), "child-1", Some("explore".to_owned()))
        }
        HookEvent::SubagentStop => {
            HookContext::subagent_stop(scope(), "child-1", Some("explore".to_owned()), "completed")
        }
        HookEvent::UserPromptSubmit => HookContext::user_prompt(scope(), "检查项目"),
        HookEvent::PreToolUse => {
            HookContext::tool_pre(scope(), "read_file", json!({"path": "a.txt"}))
        }
        HookEvent::PostToolUse => {
            HookContext::tool_post(scope(), "read_file", json!({"path": "a.txt"}), "内容")
        }
        HookEvent::Stop => {
            HookContext::stop(scope(), StopOutcome::Completed, Some("完成".into()), false)
        }
        HookEvent::PreCompact => HookContext::compact_pre(scope(), "manual"),
        HookEvent::PostCompact => HookContext::compact_post(scope(), "manual", "摘要"),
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
    let registry = HookRegistry::empty();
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
fn hooks_observe_every_event_without_blocking() {
    let registry = HookRegistry::empty();
    let hook = Arc::new(RecordingHook::new("observer", None, ""));
    registry.register(hook.clone());
    for event in [
        HookEvent::SessionStart,
        HookEvent::SessionEnd,
        HookEvent::SubagentStart,
        HookEvent::SubagentStop,
        HookEvent::UserPromptSubmit,
        HookEvent::PreToolUse,
        HookEvent::PostToolUse,
        HookEvent::Stop,
        HookEvent::PreCompact,
        HookEvent::PostCompact,
    ] {
        assert!(registry.evaluate(&context(event)).is_continue());
    }
    assert_eq!(
        hook.events(),
        vec![
            HookEvent::SessionStart,
            HookEvent::SessionEnd,
            HookEvent::SubagentStart,
            HookEvent::SubagentStop,
            HookEvent::UserPromptSubmit,
            HookEvent::PreToolUse,
            HookEvent::PostToolUse,
            HookEvent::Stop,
            HookEvent::PreCompact,
            HookEvent::PostCompact,
        ]
    );
}

#[test]
fn inject_contexts_merge_in_registration_order_and_skip_blank() {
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
    let decision = registry.evaluate(&context(HookEvent::UserPromptSubmit));
    assert_eq!(
        decision,
        HookDecision::Inject {
            context: "[first]\n上下文一\n\n[second]\n上下文二".to_owned()
        }
    );
}

#[test]
fn cloned_registry_shares_runtime_registrations() {
    let registry = HookRegistry::empty();
    let clone = registry.clone();
    clone.register(Arc::new(RecordingHook::new(
        "late",
        Some(HookEvent::Stop),
        "继续完善",
    )));
    assert!(!registry.is_empty());
    assert_eq!(
        registry.evaluate(&context(HookEvent::Stop)),
        HookDecision::Block {
            reason: "[late] 继续完善".to_owned()
        }
    );
}

#[test]
fn audit_hook_counts_all_hook_events() {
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
        assert!(registry.evaluate(&context(event)).is_continue());
    }
    let snapshot = telemetry.snapshot();
    assert_eq!(snapshot.counter_total("hook.prompt.submit"), 1);
    assert_eq!(snapshot.counter_total("hook.tool.pre"), 1);
    assert_eq!(snapshot.counter_total("hook.tool.post"), 1);
    assert_eq!(snapshot.counter_total("hook.stop"), 1);
    assert_eq!(snapshot.counter_total("hook.compact.pre"), 1);
    assert_eq!(snapshot.counter_total("hook.compact.post"), 1);
}

#[test]
fn contexts_expose_typed_payload_and_scope_accessors() {
    let prompt = context(HookEvent::UserPromptSubmit);
    assert_eq!(prompt.scope().session_id(), "s1");
    assert_eq!(prompt.scope().run_id(), "run-1");
    assert_eq!(prompt.scope().turn_id(), "turn-1");
    assert_eq!(prompt.scope().cwd(), "/workspace");
    assert_eq!(
        prompt.payload(),
        &HookPayload::UserPrompt {
            prompt: "检查项目".to_owned()
        }
    );
    let post = context(HookEvent::PostToolUse);
    assert_eq!(post.tool_name(), Some("read_file"));
    let stop = context(HookEvent::Stop);
    assert_eq!(stop.tool_name(), None);
    assert!(matches!(
        stop.payload(),
        HookPayload::Stop {
            outcome: StopOutcome::Completed,
            stop_hook_active: false,
            ..
        }
    ));
}

#[test]
fn harness_settings_reject_invalid_stop_hook_block_cap() {
    let mut settings = HarnessSettings {
        stop_hook_block_cap: 0,
        ..HarnessSettings::default()
    };
    assert!(matches!(
        settings.validate(),
        Err(HarnessSettingsError::InvalidStopHookBlockCap)
    ));
    settings.stop_hook_block_cap = 101;
    assert!(matches!(
        settings.validate(),
        Err(HarnessSettingsError::InvalidStopHookBlockCap)
    ));
    settings.stop_hook_block_cap = 8;
    assert!(settings.validate().is_ok());
}
