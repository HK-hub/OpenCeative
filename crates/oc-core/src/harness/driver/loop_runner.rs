//! Agent Loop 主循环与 turn 完成收尾。

use std::path::{Path, PathBuf};

use oc_agent::AgentRun;
use oc_protocol::{AgentRunStep, EventKind, Session, TurnResultStatus, TurnStartResult};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderToolCall;

use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const TURN_COMPLETED_METRIC: &str = "turn.completed";
const HOOK_CONTEXT_HEADER: &str = "\n\n# Harness Hook Context\n";

/// 单次 turn 循环内的共享可变状态。
pub(super) struct LoopState<'a> {
    pub(super) session: &'a Session,
    pub(super) meta: TurnMeta<'a>,
    /// 本步全部 Provider 工具调用；`ToolTicket::call_index` 始终按此列表下标解释。
    /// 执行过程中不得删除元素，否则后续 ticket 的下标会错位。
    pub(super) pending_tool_calls: Vec<ProviderToolCall>,
    /// 本步已完成的调用 id；快照据此过滤未完成项。
    pub(super) completed_tool_calls: Vec<String>,
    /// 本 turn 的基础系统提示词（按模板 + 身份 + 工作区渲染）。
    pub(super) base_system_prompt: String,
    /// UserPromptSubmit Hook 注入的附加上下文。
    pub(super) hook_context: Vec<String>,
    /// 本 turn 生效的工作目录（会话 cwd 或 worktree cwd 覆盖）。
    pub(super) cwd: PathBuf,
}

impl LoopState<'_> {
    /// 组装本模型步生效的系统提示词：基础提示词 + Hook 注入上下文。
    pub(super) fn system_prompt(&self) -> String {
        let mut prompt = self.base_system_prompt.clone();
        for context in &self.hook_context {
            prompt.push_str(HOOK_CONTEXT_HEADER);
            prompt.push_str(context);
        }
        prompt
    }
}

impl StateMachineAgentLoop {
    pub(super) async fn run_loop<'a>(
        &self,
        session: &'a Session,
        meta: TurnMeta<'a>,
        cwd: &Path,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
        hook_context: Vec<String>,
    ) -> Result<TurnStartResult, HarnessError> {
        let workspace = cwd.to_string_lossy().into_owned();
        let mut state = LoopState {
            session,
            meta,
            pending_tool_calls: Vec::new(),
            completed_tool_calls: Vec::new(),
            base_system_prompt: self.settings.render_system_prompt(&workspace),
            hook_context,
            cwd: cwd.to_path_buf(),
        };
        let mut stop_hook_active = false;
        let mut stop_continuations = 0_u32;
        loop {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            self.budget
                .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
            match run.next_step()? {
                AgentRunStep::CallModel { .. } => {
                    self.model_step(&mut state, run, cancel.clone()).await?;
                }
                AgentRunStep::CallTools { tickets } => {
                    self.tool_step(&mut state, run, tickets, cancel.clone())
                        .await?;
                }
                AgentRunStep::Done { final_response } => {
                    if let Some(feedback) = self.stop_hook_feedback(
                        &state,
                        &final_response,
                        stop_hook_active,
                        stop_continuations,
                    ) {
                        stop_continuations = stop_continuations.saturating_add(1);
                        self.deliver_stop_feedback(&state, stop_continuations, &feedback)
                            .await?;
                        run.continue_after_stop_hook()?;
                        stop_hook_active = true;
                        let snapshot = self.build_snapshot(state.meta, run, Vec::new());
                        self.save_snapshot(snapshot).await?;
                        continue;
                    }
                    return self.complete_turn(&state, run, final_response).await;
                }
            }
        }
    }

    async fn complete_turn(
        &self,
        state: &LoopState<'_>,
        run: &AgentRun,
        final_response: String,
    ) -> Result<TurnStartResult, HarnessError> {
        self.append_event(
            &state.session.id,
            EventKind::TurnCompleted,
            json!({
                event_payload::RUN_ID: state.meta.run_id,
                event_payload::TURN_ID: state.meta.turn_id,
                event_payload::CONTENT: final_response.as_str(),
                event_payload::MODEL_CALLS: run.model_calls(),
            }),
        )
        .await?;
        let snapshot = self
            .build_snapshot(state.meta, run, Vec::new())
            .finish(None, self.clock.now_ms());
        self.save_snapshot(snapshot).await?;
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
