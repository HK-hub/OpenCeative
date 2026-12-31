//! Turn 生命周期子模块：入口、启动、收尾与目标记账。
//!
//! 阶段顺序由 `driver::pipeline::TurnPipeline` 统一编排；本模块只保留可独立测试的
//! 阶段实现与对外入口委托。

mod entry;
mod finish;
mod goal_driver;
mod inbox;
mod request;
mod start;
mod start_hooks;

pub(in crate::harness::driver) use goal_driver::SingleTurnOutcome;
pub(in crate::harness::driver) use request::{TurnInvocation, resolve_effective_cwd};
pub(in crate::harness::driver) use start::StartTurnInput;

use oc_protocol::TurnStartResult;
use tokio::sync::watch;

use crate::harness::error::HarnessError;

use super::pipeline::TurnPipeline;
use super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    /// 统一 Turn 入口：委托给显式阶段流水线。
    pub(super) async fn run_turn_internal(
        &self,
        session_id: &str,
        invocation: TurnInvocation,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        TurnPipeline::new(self)
            .run(session_id, invocation, cancel)
            .await
    }
}
