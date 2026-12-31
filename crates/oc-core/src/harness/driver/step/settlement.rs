//! 未完成工具调用结算：失败/取消时为缺少 tool_result 的调用写合成错误结果。

use oc_agent::AgentRun;
use oc_protocol::EventKind;
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::super::tool_recovery::synthetic_tool_result;

pub(super) struct UnansweredToolResult {
    pub(super) call_id: String,
    pub(super) tool_name: String,
    pub(super) status: &'static str,
    pub(super) content: &'static str,
}

impl StateMachineAgentLoop {
    /// 为当前 Step 中尚未完成的工具调用追加合成错误结果与事件。
    ///
    /// 同一 UoW 内写 tool 消息、`ToolCallCompleted` 事件与清空 pending 的快照，
    /// 使后续 Provider 请求始终拥有配对的 tool_call/tool_result 历史。
    pub(super) async fn write_unanswered_tool_results(
        &self,
        state: &mut LoopState<'_>,
        run: &AgentRun,
    ) -> Result<(), HarnessError> {
        let results: Vec<UnansweredToolResult> = state
            .pending_tool_calls
            .iter()
            .filter(|call| !state.completed_tool_calls.contains(&call.id))
            .map(|call| {
                let started = state.started_tool_calls.contains(&call.id);
                let (status, content) = synthetic_tool_result(started);
                UnansweredToolResult {
                    call_id: call.id.clone(),
                    tool_name: call.name.clone(),
                    status,
                    content,
                }
            })
            .collect();
        if results.is_empty() {
            return Ok(());
        }
        let session_id = state.session.id.clone();
        let run_id = state.meta.run_id.to_owned();
        let turn_id = state.meta.turn_id.to_owned();
        let snapshot = self.build_snapshot(state.meta, run, Vec::new());
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                for result in &results {
                    let draft = MessageDraft::tool(
                        session_id.clone(),
                        result.content,
                        result.call_id.clone(),
                    );
                    repos.messages.append_message(draft).await?;
                    repos
                        .events
                        .append_event(
                            &session_id,
                            EventKind::ToolCallCompleted,
                            json!({
                                event_payload::RUN_ID: run_id,
                                event_payload::TURN_ID: turn_id,
                                event_payload::TOOL_CALL_ID: result.call_id,
                                event_payload::TOOL_NAME: result.tool_name,
                                event_payload::STATUS: result.status,
                            }),
                        )
                        .await?;
                }
                repos.run_snapshots.save(snapshot.clone()).await?;
                Ok(())
            },
        )
        .await?;
        state.pending_tool_calls.clear();
        state.completed_tool_calls.clear();
        state.started_tool_calls.clear();
        Ok(())
    }
}
