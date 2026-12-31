//! 流式输出复位测试：模型尝试被重试/丢弃时通知客户端清空已累积增量。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use common::harness_support::final_response;
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, EventListener, Harness, HarnessSettings, HookContext,
    HookEvent, HookFuture, HookOutcome, MockProvider, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, TransientEvent, TurnResultStatus};

struct RetryOnceOnFinish {
    seen: AtomicBool,
}

impl EventListener for RetryOnceOnFinish {
    fn name(&self) -> &str {
        "retry-finish-once"
    }

    fn on_event<'a>(&'a self, context: &'a HookContext) -> HookFuture<'a, HookOutcome> {
        let outcome = if context.event() == HookEvent::RequestFinish
            && !self.seen.swap(true, Ordering::SeqCst)
        {
            HookOutcome::retry("首次响应重试")
        } else {
            HookOutcome::continue_()
        };
        Box::pin(async move { outcome })
    }
}

#[tokio::test]
async fn request_finish_retry_emits_stream_reset_between_attempts() {
    let root = temp_root("oc-stream-reset");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![
        final_response("草稿"),
        final_response("最终"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    harness.hooks.register(Arc::new(RetryOnceOnFinish {
        seen: AtomicBool::new(false),
    }));
    let mut events = harness.loop_runtime.transient_events.subscribe();
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "流式输出".to_owned(), cancel)
        .await
        .expect("回合完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    assert_eq!(result.final_response, "最终");

    let mut observed = Vec::new();
    while let Ok(notification) = events.try_recv() {
        observed.push(notification.event);
    }
    let texts: Vec<&str> = observed
        .iter()
        .filter_map(|event| match event {
            TransientEvent::ModelTextDelta { delta } => Some(delta.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(texts, vec!["草稿", "最终"], "两次尝试的文本增量都应被推送");
    let reset_index = observed
        .iter()
        .position(|event| matches!(event, TransientEvent::StreamReset { .. }))
        .expect("重试前必须推送 StreamReset");
    let reset = &observed[reset_index];
    assert_eq!(
        reset,
        &TransientEvent::StreamReset {
            reason: "request_finish_retry".to_owned()
        }
    );
    assert!(
        reset_index > 0
            && matches!(
                observed[reset_index - 1],
                TransientEvent::ModelTextDelta { .. }
            )
            && matches!(
                observed[reset_index + 1],
                TransientEvent::ModelTextDelta { .. }
            ),
        "StreamReset 应位于第一次尝试与重试增量之间"
    );
}

#[test]
fn stream_reset_serializes_with_reason() {
    let value = serde_json::to_value(TransientEvent::StreamReset {
        reason: "request_finish_retry".to_owned(),
    })
    .expect("序列化 StreamReset");
    assert_eq!(
        value,
        serde_json::json!({"type": "stream_reset", "reason": "request_finish_retry"})
    );
}
