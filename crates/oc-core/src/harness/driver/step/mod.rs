//! 逻辑 Step 编排：一次模型请求与其工具批次作为一个可观测、可恢复的单元。
//!
//! Step 是 Turn 内的最小执行单元：`model_step` 完成上下文/工具快照与模型尝试，
//! 若响应包含工具调用，则在同一 Step 内执行 `AgentRun::CallTools` 批次并写回结果。
//! 任何退出路径都先结算未完成工具调用、写 `StepEnded`，再向上返回结果/错误。

mod events;
mod settlement;

use std::time::Instant;

use oc_agent::AgentRun;
use oc_protocol::AgentRunStep;
use tokio::sync::watch;

use crate::harness::error::HarnessError;

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;

pub(super) use events::{ModelStepSummary, StepEndSummary};

/// 一次逻辑 Step 的运行期信息；写入 `StepStarted` 后建立。
#[derive(Debug, Clone, Copy)]
pub(super) struct StepRuntime {
    pub(super) step: u32,
    pub(super) started_at: Instant,
}

impl StateMachineAgentLoop {
    /// 执行一个逻辑 Step：模型请求 + 可选的工具批次 + 生命周期事件。
    pub(super) async fn run_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        step: u32,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        let result = self.run_step_inner(state, run, step, cancel).await;
        let step_end_result = match &result {
            Ok(summary) => self.emit_step_ended(state, step, Some(summary), None).await,
            Err(error) => {
                self.settle_unanswered_tool_calls(state, run).await;
                // 未成功写入 StepStarted 的 Step 不应产生无配对的 StepEnded。
                if state.step_runtime.is_some()
                    && let Err(record_error) =
                        self.emit_step_ended(state, step, None, Some(error)).await
                {
                    tracing::warn!(error = %record_error, "写入 StepEnded 失败");
                }
                Ok(())
            }
        };
        state.step_tools = None;
        state.step_runtime = None;
        result?;
        step_end_result
    }

    async fn run_step_inner(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        step: u32,
        cancel: watch::Receiver<bool>,
    ) -> Result<StepEndSummary, HarnessError> {
        let model = self.model_step(state, run, step, cancel.clone()).await?;
        if state.pending_tool_calls.is_empty() {
            return Ok(StepEndSummary::text(model));
        }
        let next = run.next_step()?;
        let AgentRunStep::CallTools { tickets } = next else {
            return Err(HarnessError::Internal(
                "模型返回工具调用后状态机未进入工具步骤".to_owned(),
            ));
        };
        let tool_count = tickets.len();
        self.tool_step(state, run, tickets, cancel).await?;
        state.steer_boundary_ready = true;
        Ok(StepEndSummary::tools(model, tool_count))
    }

    /// 失败/取消后结算尚未完成的工具调用；无待结算调用时为空操作。
    async fn settle_unanswered_tool_calls(&self, state: &mut LoopState<'_>, run: &mut AgentRun) {
        if let Err(error) = self.write_unanswered_tool_results(state, run).await {
            tracing::warn!(error = %error, "写入未完成工具调用的恢复结果失败");
        }
    }
}
