//! 工具步：按调度策略分批执行工具、按 ticket 顺序回写消息并推进状态机快照。
//!
//! 相邻且声明为只读的工具调用可在同一批内并发（上限来自配置），写/命令类
//! 工具独占一批；无论并发与否，消息追加、结果记录与快照推进都严格按 ticket
//! 顺序执行，保证与串行路径可观测等价。
//!
//! - `apply`：执行单个/并发批次并应用工具结果；
//! - `hints`：指令目录提示、Skill 激活、失败恢复与预算检查；
//! - `persist`：工具结果、`ToolCallCompleted` 与快照的原子持久化；
//! - `request`：构造执行请求并绑定本步骤工具快照。

mod apply;
mod hints;
mod instruction_hints;
mod persist;
mod request;

pub(in crate::harness::driver) use request::ToolRequestFactory;

use oc_agent::AgentRun;
use oc_protocol::ToolTicket;
use tokio::sync::watch;

use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookEvent, HookPayload, ToolBatchItemPayload, ToolBatchPayload};
use crate::harness::tool_executor::{
    DefaultToolSchedulingPolicy, ToolSchedulingPolicy, plan_batches,
};

use super::hook_events::hook_blocked;
use super::loop_runner::LoopState;
use super::pipeline::stage::{StageTimer, TurnStage};
use super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(super) async fn tool_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: Vec<ToolTicket>,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        let timer = StageTimer::start(self, TurnStage::Tool);
        let result = self.execute_tool_step(state, run, tickets, cancel).await;
        match &result {
            Ok(()) => timer.finish_ok(),
            Err(error) => timer.finish_error(error.failure_code()),
        }
        result
    }

    async fn execute_tool_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: Vec<ToolTicket>,
        cancel: watch::Receiver<bool>,
    ) -> Result<(), HarnessError> {
        if let Err(error) = self
            .budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())
        {
            state.started_tool_calls.clear();
            return Err(error.into());
        }
        let scheduling = DefaultToolSchedulingPolicy::new(
            state.settings.parallel_tool_calls,
            state.settings.max_parallel_tool_calls,
        );
        let count = u32::try_from(tickets.len())
            .map_err(|_| HarnessError::Internal("工具调用数量超过 u32 上限".to_owned()))?;
        if let Err(error) = self.budget.reserve_tool_calls(state.meta.run_id, count) {
            state.started_tool_calls.clear();
            return Err(error.into());
        }
        let eligible: Vec<bool> = tickets
            .iter()
            .map(|ticket| self.allows_concurrency(state, &scheduling, ticket))
            .collect();
        let batches = plan_batches(&eligible, scheduling.max_concurrency());
        state.completed_tool_calls.clear();
        let batch_items = self
            .execute_batches(state, run, &tickets, &batches, cancel)
            .await?;
        state.prefetched_tickets.clear();
        state.prefetched_tool_results.clear();
        state.pending_tool_calls.clear();
        state.completed_tool_calls.clear();
        state.started_tool_calls.clear();
        state.step_tools = None;
        let outcome = self
            .inject_hook(
                state,
                HookEvent::PostToolBatch,
                HookPayload::ToolBatch(ToolBatchPayload {
                    tool_calls: batch_items,
                }),
            )
            .await;
        if let Some(error) = hook_blocked(HookEvent::PostToolBatch, &outcome) {
            return Err(error);
        }
        Ok(())
    }

    async fn execute_batches(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: &[ToolTicket],
        batches: &[Vec<usize>],
        cancel: watch::Receiver<bool>,
    ) -> Result<Vec<ToolBatchItemPayload>, HarnessError> {
        let mut batch_items = Vec::with_capacity(tickets.len());
        for batch in batches {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            for index in batch {
                if let Some(call) = state
                    .pending_tool_calls
                    .get(tickets[*index].call_index as usize)
                {
                    state.started_tool_calls.insert(call.id.clone());
                }
            }
            if let [index] = batch.as_slice() {
                batch_items.push(
                    self.execute_ticket(state, run, tickets[*index].clone(), cancel.clone())
                        .await?,
                );
            } else {
                batch_items.extend(
                    self.execute_parallel_batch(state, run, tickets, batch, cancel.clone())
                        .await?,
                );
            }
        }
        Ok(batch_items)
    }

    fn allows_concurrency(
        &self,
        state: &LoopState<'_>,
        scheduling: &dyn ToolSchedulingPolicy,
        ticket: &ToolTicket,
    ) -> bool {
        let Some(call) = state.pending_tool_calls.get(ticket.call_index as usize) else {
            return false;
        };
        let Ok(arguments) = serde_json::from_str::<serde_json::Value>(&call.arguments) else {
            return false;
        };
        state
            .step_tools
            .as_ref()
            .and_then(|catalog| catalog.get(&call.name))
            .is_some_and(|pinned| scheduling.allows_concurrent(pinned.tool().as_ref(), &arguments))
    }
}
