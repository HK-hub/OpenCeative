//! Turn 循环阶段：`AgentRun` 状态机推进、steer 安全边界、Stop Hook 与 TurnCompleted 收尾。

use oc_agent::AgentRun;
use oc_protocol::{AgentRunStep, EventKind, TurnResultStatus, TurnStartResult};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::stage::{StageTimer, TurnStage};

const TURN_COMPLETED_METRIC: &str = "turn.completed";

impl StateMachineAgentLoop {
    pub(super) async fn run_loop(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        let mut stop_state = StopHookState::default();
        loop {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            self.budget
                .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
            match run.next_step()? {
                AgentRunStep::CallModel { step } => {
                    if state.steer_boundary_ready {
                        self.deliver_boundary_steers(state).await?;
                        state.steer_boundary_ready = false;
                    }
                    self.run_step(state, run, step, cancel.clone()).await?;
                }
                AgentRunStep::CallTools { .. } => {
                    return Err(HarnessError::Internal(
                        "工具调用批次必须在模型 Step 内执行".to_owned(),
                    ));
                }
                AgentRunStep::Done { final_response } => {
                    if let Some(result) = self
                        .handle_done_step(
                            state,
                            run,
                            final_response,
                            cancel.clone(),
                            &mut stop_state,
                        )
                        .await?
                    {
                        return Ok(result);
                    }
                }
            }
        }
    }

    async fn handle_done_step(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        final_response: String,
        cancel: watch::Receiver<bool>,
        stop_state: &mut StopHookState,
    ) -> Result<Option<TurnStartResult>, HarnessError> {
        state.steer_boundary_ready = false;
        let stop = StageTimer::start(self, TurnStage::Stop);
        let feedback = self
            .stop_hook_feedback(
                state,
                &final_response,
                stop_state.active,
                stop_state.continuations,
            )
            .await;
        stop.finish_ok();
        if let Some(feedback) = feedback {
            stop_state.continuations = stop_state.continuations.saturating_add(1);
            self.deliver_stop_feedback(state, stop_state.continuations, &feedback)
                .await?;
            run.continue_after_stop_hook()?;
            stop_state.active = true;
            let snapshot = self.build_snapshot(state.meta, run, Vec::new());
            self.save_snapshot(snapshot).await?;
            return Ok(None);
        }
        if let Err(error) = self.absorb_background_compaction(state, None).await {
            tracing::warn!(error = %error, "回合结束汇合后台压缩失败");
        }
        self.maybe_extract_memories(state, cancel).await;
        Ok(Some(self.complete_turn(state, run, final_response).await?))
    }

    async fn maybe_extract_memories(&self, state: &LoopState<'_>, cancel: watch::Receiver<bool>) {
        if !state.settings.memory.auto_extract_enabled {
            return;
        }
        match self.messages.list_messages(&state.session.id).await {
            Ok(messages) => {
                self.extract_turn_memories(state, &messages, cancel).await;
            }
            Err(error) => {
                tracing::warn!(error = %error, "读取消息失败，跳过自动记忆提炼");
            }
        }
    }

    async fn complete_turn(
        &self,
        state: &LoopState<'_>,
        run: &AgentRun,
        final_response: String,
    ) -> Result<TurnStartResult, HarnessError> {
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::CONTENT: final_response.as_str(),
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(state.meta, run, Vec::new())
            .finish(None, self.clock.now_ms());
        let session_id = state.session.id.as_str();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnCompleted, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await?;
        self.telemetry.counter(TURN_COMPLETED_METRIC, 1, &[]);
        Ok(TurnStartResult {
            run_id: state.meta.run_id.to_owned(),
            turn_id: state.meta.turn_id.to_owned(),
            status: TurnResultStatus::Completed,
            final_response,
            model_calls: run.model_calls(),
        })
    }
}

#[derive(Default)]
struct StopHookState {
    active: bool,
    continuations: u32,
}
