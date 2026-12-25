//! Agent Loop 与 Turn 协调端口。

use oc_protocol::TurnStartResult;
use tokio::sync::watch;

use super::error::TurnError;
use super::types::{AgentLoopFuture, LoopRequest, RecoveryReport};
use crate::harness::error::HarnessError;

/// 可替换的 Agent Loop 端口。
pub trait AgentLoop: Send + Sync {
    /// 执行一轮完整 turn。
    fn run(
        &self,
        request: LoopRequest,
        cancel: watch::Receiver<bool>,
    ) -> AgentLoopFuture<'_, Result<TurnStartResult, HarnessError>>;
}

/// Turn 协调器端口：并发登记、取消与崩溃恢复。
pub trait TurnCoordinator: Send + Sync {
    /// 取消会话中运行中的 turn。
    fn cancel_turn(&self, session_id: &str) -> bool;
    /// 扫描未完成快照并安全终止。
    fn recover_turns(&self) -> AgentLoopFuture<'_, Result<RecoveryReport, TurnError>>;
}
