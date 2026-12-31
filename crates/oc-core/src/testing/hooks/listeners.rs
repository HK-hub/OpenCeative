//! Hook 监听器执行模式、后台任务、超时、会话结束与设置校验测试。

use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use tokio::sync::Notify;

use crate::harness::hooks::{
    AsyncEventListener, HOOK_SESSION_END_REASON_SHUTDOWN, HookEvent, HookFailureMode, HookOutcome,
    HookRegistry, HooksSettings, RecordingHook,
};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};
use crate::harness::telemetry::InMemoryTelemetry;

use super::support::context;

const WAIT_TIMEOUT: Duration = Duration::from_secs(1);
const TIMEOUT_SETTING_MS: u64 = 25;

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
