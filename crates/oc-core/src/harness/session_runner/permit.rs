//! 会话 turn 许可：持有 `TurnGuard` 并执行一次 Inbox/Injected turn。

use std::sync::Arc;

use oc_protocol::TurnStartResult;
use tokio::sync::watch;

use crate::domain::repositories::WakeSource;
use crate::harness::approval::UnattendedApprovalGateway;
use crate::harness::cron::UnattendedApproval;
use crate::harness::driver::{AgentLoopFactory, TurnGuard};
use crate::harness::error::HarnessError;
use crate::harness::telemetry::TelemetrySink;

const WAKE_COMPLETED_METRIC: &str = "wake.completed";
const WAKE_FAILED_METRIC: &str = "wake.failed";
const SOURCE_ATTR: &str = "source";

/// 单次会话 turn 的单活许可；析构自动释放 `TurnGuard`。
pub struct SessionTurnPermit {
    pub(super) factory: Arc<AgentLoopFactory>,
    pub(super) telemetry: Arc<dyn TelemetrySink>,
    pub(super) source: WakeSource,
    pub(super) session_id: String,
    pub(super) cancel: watch::Receiver<bool>,
    pub(super) guard: TurnGuard,
}

impl SessionTurnPermit {
    /// 运行一次已注入消息的 turn（后台/子代理/团队/Cron/问题恢复）。
    pub async fn run_injected(self) -> Result<TurnStartResult, HarnessError> {
        self.run(false).await
    }

    /// 运行一次 Inbox 批次 turn（开始事务内重新选择批次并原子投递）。
    pub async fn run_inbox(self) -> Result<TurnStartResult, HarnessError> {
        self.run(true).await
    }

    async fn run(self, inbox: bool) -> Result<TurnStartResult, HarnessError> {
        let Self {
            factory,
            telemetry,
            source,
            session_id,
            cancel,
            guard,
        } = self;
        let driver = if source == WakeSource::Cron {
            let policy = factory.settings().snapshot().cron.unattended_approval;
            if policy == UnattendedApproval::Inherit {
                factory.build_default()
            } else {
                let approvals = Arc::new(UnattendedApprovalGateway::new(
                    Arc::clone(factory.approvals()),
                    policy,
                ));
                factory.build_scoped(
                    Arc::clone(factory.tools()),
                    Arc::clone(factory.settings()),
                    approvals,
                )
            }
        } else {
            factory.build_default()
        };
        let result = if inbox {
            driver.run_inbox_turn(&session_id, cancel).await
        } else {
            driver.run_injected_turn(&session_id, cancel).await
        };
        let attrs = [(SOURCE_ATTR, source.as_str())];
        match &result {
            Ok(_) => telemetry.counter(WAKE_COMPLETED_METRIC, 1, &attrs),
            Err(_) => telemetry.counter(WAKE_FAILED_METRIC, 1, &attrs),
        }
        drop(guard);
        result
    }
}
