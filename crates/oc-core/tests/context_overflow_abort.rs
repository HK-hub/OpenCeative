//! 上下文溢出恢复的中止测试：摘要墙钟超时与用户取消。

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::overflow_support::{
    claim_epoch, last_turn_failure_reason, recovery_settings, seed_old_history,
    service_with_provider, start_turn_rpc,
};
use common::{setup_session, temp_root};
use oc_agent::AgentSettings;
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, CancelToken, ChatProvider, ChatRequest, HookRegistry,
    InMemoryToolRegistry, ProviderError, ProviderFuture, ProviderStream, RulePolicyEvaluator,
    StateMachineAgentLoop, default_code_rules,
};
use oc_protocol::{ApprovalDecision, JsonRpcErrorCode, TurnResultStatus};
use tokio::sync::Notify;

struct PendingAfterOverflowProvider {
    calls: AtomicUsize,
}

impl ChatProvider for PendingAfterOverflowProvider {
    fn stream(
        &self,
        _request: ChatRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if call == 0 {
                return Err(ProviderError::ContextOverflow("overflow".to_owned()));
            }
            std::future::pending::<Result<ProviderStream, ProviderError>>().await
        })
    }
}

#[tokio::test]
async fn overflow_compaction_respects_run_wall_time_budget() {
    let root = temp_root("opencreative-overflow-wall-time");
    let (repositories, session_id) = setup_session(&root).await;
    let lease_epoch = claim_epoch(&repositories, &session_id).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = Arc::new(PendingAfterOverflowProvider {
        calls: AtomicUsize::new(0),
    });
    let mut settings = recovery_settings(true);
    settings.agent = AgentSettings {
        max_wall_time_ms: 1_000,
        ..AgentSettings::default()
    };
    let service = service_with_provider(
        repositories.clone(),
        provider.clone() as Arc<dyn ChatProvider>,
        settings,
    );

    let rpc = tokio::time::timeout(
        Duration::from_secs(3),
        start_turn_rpc(&service, &session_id, lease_epoch, "继续"),
    )
    .await
    .expect("墙钟预算必须在测试超时前终止压缩");
    assert_eq!(
        rpc.error.expect("压缩超时应失败").code,
        JsonRpcErrorCode::TURN_FAILED
    );
    assert_eq!(provider.calls.load(Ordering::SeqCst), 2);
    assert_eq!(
        last_turn_failure_reason(&repositories, &session_id)
            .await
            .as_deref(),
        Some("wall_time_budget_exhausted")
    );
}

struct CancelOnSummaryProvider {
    calls: AtomicUsize,
    summary_started: Notify,
}

impl CancelOnSummaryProvider {
    fn new() -> Self {
        Self {
            calls: AtomicUsize::new(0),
            summary_started: Notify::new(),
        }
    }
}

impl ChatProvider for CancelOnSummaryProvider {
    fn stream(
        &self,
        _request: ChatRequest,
        cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<ProviderStream, ProviderError>> {
        let call = self.calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async move {
            if call == 0 {
                return Err(ProviderError::ContextOverflow("overflow".to_owned()));
            }
            self.summary_started.notify_one();
            let mut cancel = cancel;
            loop {
                if *cancel.borrow() {
                    return Err(ProviderError::Cancelled);
                }
                if cancel.changed().await.is_err() {
                    return Err(ProviderError::Cancelled);
                }
            }
        })
    }
}

#[tokio::test]
async fn cancelled_summary_marks_turn_cancelled_without_compaction() {
    let root = temp_root("opencreative-overflow-cancel");
    let (repositories, session_id) = setup_session(&root).await;
    seed_old_history(&repositories, &session_id).await;
    let provider = Arc::new(CancelOnSummaryProvider::new());
    let driver = StateMachineAgentLoop::new(AgentLoopDeps {
        repositories: repositories.clone(),
        provider: Arc::clone(&provider) as Arc<dyn ChatProvider>,
        tools: Arc::new(InMemoryToolRegistry::builtin_code()),
        policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
        approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
        settings: Arc::new(recovery_settings(true)),
        hooks: Arc::new(HookRegistry::empty()),
    });
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let session_id_for_run = session_id.clone();
    let run = tokio::spawn(async move {
        driver
            .run_turn(&session_id_for_run, "继续".to_owned(), cancel_rx)
            .await
    });
    provider.summary_started.notified().await;
    cancel_tx.send(true).expect("发送取消信号");
    let result = tokio::time::timeout(Duration::from_secs(2), run)
        .await
        .expect("取消路径不得超时")
        .expect("任务可 join")
        .expect("取消应返回 turn 结果");
    assert_eq!(result.status, TurnResultStatus::Cancelled);
    assert!(
        repositories
            .compactions
            .latest_compaction(&session_id)
            .await
            .expect("读取压缩记录")
            .is_none()
    );
}
