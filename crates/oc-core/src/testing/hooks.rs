//! Hook 体系白盒测试：事件覆盖、求值聚合、同步/异步监听器、后台执行、共享注册与审计计数。

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use tokio::sync::Notify;

use crate::harness::hooks::{
    AsyncEventListener, CompactPayload, ConfigChangePayload, ContextPayload, EnvironmentPayload,
    FileChangedPayload, HOOK_SESSION_END_REASON_SHUTDOWN, HookContext, HookEvent, HookFailureMode,
    HookOutcome, HookPayload, HookRegistry, HookScope, HooksSettings, InstructionsPayload,
    ModelSwitchPayload, NotificationPayload, PermissionPayload, PromptPayload, RecordingHook,
    SessionPayload, StopOutcome, TaskPayload, ToolBatchPayload, ToolPayload, TurnPayload,
    UserPromptPayload, WorktreePayload,
};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};
use crate::harness::telemetry::InMemoryTelemetry;

const WAIT_TIMEOUT: Duration = Duration::from_secs(1);
const TIMEOUT_SETTING_MS: u64 = 25;

fn scope() -> HookScope {
    HookScope::new("s1", "run-1", "turn-1", "/workspace")
}

fn session_for_scope_test() -> oc_protocol::Session {
    oc_protocol::Session {
        id: "s1".to_owned(),
        project_id: "p1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: Some("review".to_owned()),
        title: "test".to_owned(),
        cwd: "/workspace".to_owned(),
        worktree: None,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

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

fn context(event: HookEvent) -> HookContext {
    match event {
        HookEvent::SessionStart => HookContext::session_start(scope(), "start"),
        HookEvent::SessionReady => {
            HookContext::session_ready(scope(), SessionPayload::ready("test-model", "default", 0))
        }
        HookEvent::SessionEnd => HookContext::session_end(scope(), "end"),
        HookEvent::InstructionsLoaded => HookContext::instructions_loaded(
            scope(),
            InstructionsPayload {
                file_path: "/workspace/AGENTS.md".to_owned(),
                memory_type: "Project".to_owned(),
                load_reason: "session_start".to_owned(),
            },
        ),
        HookEvent::EnvironmentResolved => HookContext::environment_resolved(
            scope(),
            EnvironmentPayload {
                workspace: "/workspace".to_owned(),
                platform: "linux-x86_64".to_owned(),
                shell: "bash".to_owned(),
                date_utc: "2026-12-30".to_owned(),
                git_branch: None,
                git_dirty: None,
            },
        ),
        HookEvent::CwdChanged => HookContext::cwd_changed(scope(), "/old", "test"),
        HookEvent::ConfigChange => HookContext::config_change(
            scope(),
            ConfigChangePayload {
                source: "reload".to_owned(),
                generation: 1,
                restart_required: false,
            },
        ),
        HookEvent::UserPromptSubmit => HookContext::user_prompt(scope(), "检查项目"),
        HookEvent::TurnStart => HookContext::turn_start(
            scope(),
            TurnPayload {
                model: Some("test-model".to_owned()),
                from_inbox: false,
                top_level: true,
            },
        ),
        HookEvent::PromptAssemble => HookContext::prompt_assemble(
            scope(),
            PromptPayload {
                template: "default".to_owned(),
                ..PromptPayload::default()
            },
        ),
        HookEvent::PromptAssembled => HookContext::prompt_assembled(
            scope(),
            PromptPayload {
                template: "default".to_owned(),
                prompt_chars: 128,
                ..PromptPayload::default()
            },
        ),
        HookEvent::ContextReady => HookContext::context_ready(scope(), ContextPayload::default()),
        HookEvent::ModelResolved => HookContext::model_resolved(scope(), Default::default()),
        HookEvent::PreModelSwitch => HookContext::pre_model_switch(
            scope(),
            ModelSwitchPayload {
                from_model: "a".to_owned(),
                to_model: "b".to_owned(),
                reason: "overloaded".to_owned(),
                source: "auto".to_owned(),
            },
        ),
        HookEvent::PostModelSwitch => HookContext::post_model_switch(
            scope(),
            ModelSwitchPayload {
                from_model: "a".to_owned(),
                to_model: "b".to_owned(),
                reason: "overloaded".to_owned(),
                source: "auto".to_owned(),
            },
        ),
        HookEvent::PreModelRequest => HookContext::pre_model_request(scope(), Default::default()),
        HookEvent::PostModelRequest => HookContext::post_model_request(scope(), Default::default()),
        HookEvent::ModelRequestFailed => {
            HookContext::model_request_failed(scope(), Default::default())
        }
        HookEvent::PreToolUse => HookContext::tool_pre(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})),
        ),
        HookEvent::PostToolUse => HookContext::tool_post(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})).with_output("内容", None),
        ),
        HookEvent::PostToolUseFailure => HookContext::tool_post_failure(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})).with_error("失败", None),
        ),
        HookEvent::PostToolBatch => HookContext::tool_batch(scope(), ToolBatchPayload::default()),
        HookEvent::PermissionRequest => HookContext::permission_request(
            scope(),
            PermissionPayload {
                tool_name: "read_file".to_owned(),
                tool_input: json!({"path": "a.txt"}),
                ..PermissionPayload::default()
            },
        ),
        HookEvent::PermissionDenied => HookContext::permission_denied(
            scope(),
            PermissionPayload {
                tool_name: "write_file".to_owned(),
                tool_input: json!({"path": "a.txt"}),
                reason: Some("策略拒绝".to_owned()),
                ..PermissionPayload::default()
            },
        ),
        HookEvent::FileChanged => HookContext::file_changed(
            scope(),
            FileChangedPayload {
                path: "a.txt".to_owned(),
                operation: "write".to_owned(),
                tool: "write_file".to_owned(),
                ..FileChangedPayload::default()
            },
        ),
        HookEvent::PreCompact => HookContext::compact_pre(scope(), "manual"),
        HookEvent::PostCompact => HookContext::compact_post(scope(), CompactPayload::new("manual")),
        HookEvent::TaskCreated => HookContext::task_created(
            scope(),
            TaskPayload {
                subject: "检查项目".to_owned(),
                ..TaskPayload::default()
            },
        ),
        HookEvent::TaskCompleted => HookContext::task_completed(
            scope(),
            TaskPayload {
                task_id: Some("task-1".to_owned()),
                subject: "检查项目".to_owned(),
                status: Some("completed".to_owned()),
                ..TaskPayload::default()
            },
        ),
        HookEvent::WorktreeCreate => HookContext::worktree_create(
            scope(),
            WorktreePayload {
                name: "wt-1".to_owned(),
                ..WorktreePayload::default()
            },
        ),
        HookEvent::WorktreeRemove => HookContext::worktree_remove(
            scope(),
            WorktreePayload {
                name: "wt-1".to_owned(),
                discard_changes: Some(false),
                ..WorktreePayload::default()
            },
        ),
        HookEvent::Notification => HookContext::notification(
            scope(),
            NotificationPayload {
                kind: "background_task".to_owned(),
                message: "后台任务完成".to_owned(),
                session_id: Some("s1".to_owned()),
            },
        ),
        HookEvent::Stop => {
            HookContext::stop(scope(), StopOutcome::Completed, Some("完成".into()), false)
        }
        HookEvent::StopFailure => HookContext::stop_failure(scope(), "provider_error"),
        HookEvent::Interrupt => HookContext::interrupt(scope()),
        HookEvent::SubagentStart => {
            HookContext::subagent_start(scope(), "child-1", Some("explore".to_owned()), None, None)
        }
        HookEvent::SubagentStop => {
            HookContext::subagent_stop(scope(), "child-1", Some("explore".to_owned()), "completed")
        }
    }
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

#[tokio::test]
async fn background_listener_does_not_block_main_flow() {
    let registry = HookRegistry::empty();
    let gate = Arc::new(Notify::new());
    let finished = Arc::new(Notify::new());
    let listener_gate = gate.clone();
    let listener_finished = finished.clone();
    let listener = AsyncEventListener::new("background", move |_context| {
        let gate = listener_gate.clone();
        let finished = listener_finished.clone();
        Box::pin(async move {
            gate.notified().await;
            finished.notify_one();
            HookOutcome::continue_()
        })
    })
    .background();
    registry.register(Arc::new(listener));
    let outcome = tokio::time::timeout(
        WAIT_TIMEOUT,
        registry.evaluate_async(&context(HookEvent::SessionStart)),
    )
    .await
    .expect("后台监听器不得阻塞主流程");
    assert!(outcome.is_continue());
    gate.notify_one();
    tokio::time::timeout(WAIT_TIMEOUT, finished.notified())
        .await
        .expect("后台监听器应在放行后完成");
}

#[tokio::test]
async fn disabled_hook_registry_skips_all_listeners() {
    let settings = HarnessSettings {
        hooks: HooksSettings {
            enabled: false,
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let registry =
        HookRegistry::builtin_with_settings(Arc::new(InMemoryTelemetry::new()), Arc::new(settings));
    let hook = Arc::new(RecordingHook::new(
        "blocked",
        Some(HookEvent::SessionStart),
        "不应执行",
    ));
    registry.register(hook.clone());
    let outcome = registry
        .evaluate_async(&context(HookEvent::SessionStart))
        .await;
    assert!(outcome.is_continue());
    assert!(hook.events().is_empty(), "总开关关闭时不得执行监听器");
}

#[tokio::test]
async fn sequential_listener_mode_runs_in_registration_order_without_overlap() {
    let settings = HarnessSettings {
        hooks: HooksSettings {
            parallel_listeners: false,
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let registry =
        HookRegistry::builtin_with_settings(Arc::new(InMemoryTelemetry::new()), Arc::new(settings));
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    for name in ["first", "second"] {
        let active = Arc::clone(&active);
        let peak = Arc::clone(&peak);
        registry.register(Arc::new(AsyncEventListener::new(name, move |_context| {
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            Box::pin(async move {
                let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(current, Ordering::SeqCst);
                tokio::task::yield_now().await;
                active.fetch_sub(1, Ordering::SeqCst);
                HookOutcome::continue_()
            })
        })));
    }
    registry
        .evaluate_async(&context(HookEvent::SessionStart))
        .await;
    assert_eq!(peak.load(Ordering::SeqCst), 1, "串行模式不得重叠执行");
}

#[tokio::test]
async fn background_listener_limit_drops_excess_tasks() {
    let settings = HarnessSettings {
        hooks: HooksSettings {
            max_background_tasks: 1,
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let telemetry = Arc::new(InMemoryTelemetry::new());
    let registry = HookRegistry::builtin_with_settings(telemetry.clone(), Arc::new(settings));
    let gate = Arc::new(Notify::new());
    let first_gate = Arc::clone(&gate);
    registry.register(Arc::new(
        AsyncEventListener::new("holder", move |_context| {
            let gate = Arc::clone(&first_gate);
            Box::pin(async move {
                gate.notified().await;
                HookOutcome::continue_()
            })
        })
        .background(),
    ));
    registry
        .evaluate_async(&context(HookEvent::SessionStart))
        .await;
    let called = Arc::new(AtomicBool::new(false));
    let second_called = Arc::clone(&called);
    registry.register(Arc::new(
        AsyncEventListener::new("excess", move |_context| {
            second_called.store(true, Ordering::SeqCst);
            Box::pin(async { HookOutcome::continue_() })
        })
        .background(),
    ));
    registry.evaluate_async(&context(HookEvent::Stop)).await;
    assert!(
        !called.load(Ordering::SeqCst),
        "超过上限的后台监听器应被丢弃"
    );
    assert!(
        telemetry
            .snapshot()
            .counter_total("hook.background.dropped")
            >= 1,
        "超限后台任务必须记录丢弃指标"
    );
    gate.notify_one();
}

#[tokio::test]
async fn end_active_sessions_emits_session_end_once_and_clears_sessions() {
    let registry = HookRegistry::empty();
    let hook = Arc::new(RecordingHook::new("observer", None, ""));
    registry.register(hook.clone());
    assert!(
        registry
            .evaluate_async(&context(HookEvent::SessionStart))
            .await
            .is_continue()
    );
    assert!(
        registry
            .evaluate_async(&context(HookEvent::UserPromptSubmit))
            .await
            .is_continue()
    );
    registry
        .end_active_sessions(HOOK_SESSION_END_REASON_SHUTDOWN)
        .await;
    assert_eq!(
        hook.events(),
        vec![
            HookEvent::SessionStart,
            HookEvent::UserPromptSubmit,
            HookEvent::SessionEnd
        ]
    );
    registry
        .end_active_sessions(HOOK_SESSION_END_REASON_SHUTDOWN)
        .await;
    assert_eq!(hook.events().len(), 3, "清空后不得重复触发 SessionEnd");
}

#[tokio::test]
async fn blocking_listener_timeout_respects_block_failure_mode() {
    let settings = HarnessSettings {
        hooks: HooksSettings {
            listener_timeout_ms: TIMEOUT_SETTING_MS,
            listener_failure_mode: HookFailureMode::Block,
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let registry =
        HookRegistry::builtin_with_settings(Arc::new(InMemoryTelemetry::new()), Arc::new(settings));
    registry.register(Arc::new(AsyncEventListener::new("stalled", |_context| {
        Box::pin(pending::<HookOutcome>())
    })));
    let outcome = registry.evaluate_async(&context(HookEvent::Stop)).await;
    assert_eq!(outcome.block_reason(), Some("[stalled] 监听器执行超时"));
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
