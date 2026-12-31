//! 工具步：按调度策略分批执行工具、按 ticket 顺序回写消息并推进状态机快照。
//!
//! 相邻且声明为只读的工具调用可在同一批内并发（上限来自配置），写/命令类
//! 工具独占一批；无论并发与否，消息追加、结果记录与快照推进都严格按 ticket
//! 顺序执行，保证与串行路径可观测等价。

use futures_util::stream::{self, StreamExt};
use oc_agent::{AgentRun, ToolResult};
use oc_protocol::{EventKind, ToolTicket};
use std::sync::Arc;
use tokio::sync::watch;

use crate::config_system::EffectiveScope;
use crate::constants::event_payload;
use crate::domain::models::{MessageDraft, RunSnapshot};
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookEvent, HookPayload, ToolBatchItemPayload, ToolBatchPayload};
use crate::harness::policy::PolicyScope;
use crate::harness::provider::ProviderToolCall;
use crate::harness::recovery::{FailureKind, RecoveryAction, RecoveryDecision, RecoveryReason};
use crate::harness::tool_executor::{
    DefaultToolSchedulingPolicy, ToolExecutionRecord, ToolExecutionRequest, ToolSchedulingPolicy,
    arguments_digest, plan_batches,
};

use super::hook_events::{hook_blocked, push_hook_context};
use super::loop_runner::LoopState;
use super::pipeline::stage::{StageTimer, TurnStage};
use super::state_machine::StateMachineAgentLoop;

mod instruction_hints;

const MISSING_PROVIDER_CALL: &str = "工具 ticket 缺少对应的 Provider 调用";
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
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        let scheduling = DefaultToolSchedulingPolicy::new(
            state.settings.parallel_tool_calls,
            state.settings.max_parallel_tool_calls,
        );
        let count = u32::try_from(tickets.len())
            .map_err(|_| HarnessError::Internal("工具调用数量超过 u32 上限".to_owned()))?;
        self.budget.reserve_tool_calls(state.meta.run_id, count)?;
        let eligible: Vec<bool> = tickets
            .iter()
            .map(|ticket| self.allows_concurrency(state, &scheduling, ticket))
            .collect();
        let batches = plan_batches(&eligible, scheduling.max_concurrency());
        state.completed_tool_calls.clear();
        let mut batch_items = Vec::with_capacity(tickets.len());
        for batch in batches {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            if let [index] = batch.as_slice() {
                batch_items.push(
                    self.execute_ticket(state, run, tickets[*index].clone(), cancel.clone())
                        .await?,
                );
            } else {
                batch_items.extend(
                    self.execute_parallel_batch(state, run, &tickets, &batch, cancel.clone())
                        .await?,
                );
            }
        }
        state.pending_tool_calls.clear();
        state.completed_tool_calls.clear();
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
        self.tools
            .get(&call.name)
            .is_some_and(|tool| scheduling.allows_concurrent(tool.as_ref(), &arguments))
    }

    async fn execute_ticket(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        ticket: ToolTicket,
        cancel: watch::Receiver<bool>,
    ) -> Result<ToolBatchItemPayload, HarnessError> {
        let call = state
            .pending_tool_calls
            .get(ticket.call_index as usize)
            .cloned()
            .ok_or_else(|| HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned()))?;
        let request = self.build_tool_request(state, &ticket, &call);
        let record = self.executor.execute(request, cancel).await?;
        self.apply_tool_result(state, run, ticket, call, record)
            .await
    }

    async fn execute_parallel_batch(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        tickets: &[ToolTicket],
        batch: &[usize],
        cancel: watch::Receiver<bool>,
    ) -> Result<Vec<ToolBatchItemPayload>, HarnessError> {
        let mut prepared = Vec::with_capacity(batch.len());
        for index in batch {
            let ticket = tickets[*index].clone();
            let call = state
                .pending_tool_calls
                .get(ticket.call_index as usize)
                .cloned()
                .ok_or_else(|| HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned()))?;
            let request = self.build_tool_request(state, &ticket, &call);
            prepared.push((ticket, call, request));
        }
        // `buffered` 保证并发上限与输出顺序：结果顺序始终与 batch 顺序一致。
        let futures = prepared.into_iter().map(|(ticket, call, request)| {
            let cancel = cancel.clone();
            async move {
                let record = self.executor.execute(request, cancel).await;
                (ticket, call, record)
            }
        });
        let results: Vec<(
            ToolTicket,
            ProviderToolCall,
            Result<ToolExecutionRecord, HarnessError>,
        )> = stream::iter(futures).buffered(batch.len()).collect().await;
        let mut items = Vec::with_capacity(results.len());
        for (ticket, call, record) in results {
            items.push(
                self.apply_tool_result(state, run, ticket, call, record?)
                    .await?,
            );
        }
        Ok(items)
    }

    async fn apply_tool_result(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        ticket: ToolTicket,
        call: ProviderToolCall,
        record: ToolExecutionRecord,
    ) -> Result<ToolBatchItemPayload, HarnessError> {
        let is_error = record.output.is_error;
        let output_text = record.output.content.clone();
        let item = ToolBatchItemPayload {
            tool_name: call.name.clone(),
            tool_input: serde_json::from_str(&call.arguments).unwrap_or(serde_json::Value::Null),
            tool_use_id: call.id.clone(),
            is_error,
            tool_output: Some(output_text),
        };
        push_hook_context(state, &record.hook_context);
        if call.name != oc_protocol::tools::GET_GOAL {
            state.progress_tool_calls = state.progress_tool_calls.saturating_add(1);
        }
        self.record_instruction_hints(state, &call.arguments).await;
        self.activate_skill_if_loaded(state, &call, is_error).await;
        let fingerprint = format!("{}:{}", call.name, arguments_digest(&call.arguments));
        run.record_tool_result(ToolResult {
            ticket_id: ticket.id,
            output: record.output.content.clone(),
            is_error,
        })?;
        let failure_attempts = self.note_tool_outcome(state, &fingerprint, is_error);
        if failure_attempts.is_none() {
            state.completed_tool_calls.push(call.id.clone());
        }
        let pending = pending_tool_calls(state);
        let snapshot = self.build_snapshot(state.meta, run, pending);
        let event = serde_json::json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::TOOL_CALL_ID: call.id.as_str(),
            event_payload::TOOL_NAME: call.name.as_str(),
            event_payload::STATUS: record.status.as_str(),
        });
        let attachments = record.output.attachments.clone();
        let draft = MessageDraft::tool(state.session.id.clone(), record.output.content, call.id)
            .with_attachments(attachments);
        self.persist_tool_result(draft, snapshot, event).await?;
        self.finish_tool_outcome(state, &call.name, failure_attempts)
            .await?;
        Ok(item)
    }

    async fn activate_skill_if_loaded(
        &self,
        state: &mut LoopState<'_>,
        call: &ProviderToolCall,
        is_error: bool,
    ) {
        if is_error || call.name != oc_protocol::tools::LOAD_SKILL {
            return;
        }
        let Ok(arguments) = serde_json::from_str::<serde_json::Value>(&call.arguments) else {
            return;
        };
        let Some(name) = arguments.get("name").and_then(serde_json::Value::as_str) else {
            return;
        };
        let name = name.trim().to_owned();
        if name.is_empty() {
            return;
        }
        let catalog = Arc::clone(&self.skills);
        let project_dir = state.cwd.clone();
        let loaded = tokio::task::spawn_blocking(move || catalog.load(&name, &project_dir)).await;
        if let Ok(Ok(document)) = loaded
            && !state
                .active_skills
                .iter()
                .any(|existing| existing.name == document.metadata.name)
        {
            state
                .active_skills
                .push(super::loop_runner::ActiveSkillScope {
                    name: document.metadata.name,
                    allowed_tools: document.metadata.allowed_tools,
                    model: document.metadata.model,
                });
        }
    }

    fn note_tool_outcome(
        &self,
        state: &mut LoopState<'_>,
        fingerprint: &str,
        is_error: bool,
    ) -> Option<u32> {
        if !is_error {
            state.recovery.clear_tool_failure(fingerprint);
            return None;
        }
        let attempts = state.recovery.record_tool_failure(fingerprint.to_owned());
        let threshold = state.settings.recovery.tool_failure_threshold;
        (attempts >= threshold).then_some(attempts)
    }

    async fn persist_tool_result(
        &self,
        draft: MessageDraft,
        snapshot: RunSnapshot,
        event: serde_json::Value,
    ) -> Result<(), HarnessError> {
        let session_id = draft.session_id.clone();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos.messages.append_message(draft).await?;
                repos
                    .events
                    .append_event(&session_id, EventKind::ToolCallCompleted, event)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await
    }

    async fn record_instruction_hints(&self, state: &mut LoopState<'_>, arguments: &str) {
        let max_tracked_dirs = state.settings.instructions.max_tracked_dirs;
        if state.instruction_dirs.len() >= max_tracked_dirs {
            return;
        }
        let cwd = state.cwd.clone();
        let arguments = arguments.to_owned();
        let dirs = tokio::task::spawn_blocking(move || {
            instruction_hints::collect_instruction_dirs(&cwd, &arguments)
        })
        .await
        .unwrap_or_default();
        for dir in dirs {
            if state.instruction_dirs.len() >= max_tracked_dirs {
                break;
            }
            state.instruction_dirs.insert(dir);
        }
    }

    async fn finish_tool_outcome(
        &self,
        state: &LoopState<'_>,
        tool: &str,
        failure_attempts: Option<u32>,
    ) -> Result<(), HarnessError> {
        if let Some(attempts) = failure_attempts {
            let decision = RecoveryDecision {
                failure: FailureKind::ToolFailureLoop,
                reason: RecoveryReason::ToolFailureLoop,
                action: RecoveryAction::Fail,
            };
            self.emit_recovery(state, &decision).await;
            return Err(HarnessError::ToolFailureLoop {
                tool: tool.to_owned(),
                attempts,
            });
        }
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        Ok(())
    }

    fn build_tool_request(
        &self,
        state: &LoopState<'_>,
        ticket: &ToolTicket,
        call: &ProviderToolCall,
    ) -> ToolExecutionRequest {
        let session = state.session;
        let meta = state.meta;
        let allowed_tools = state
            .effective_allowed_tools()
            .map(|names| Arc::new(names.into_iter().collect::<std::collections::BTreeSet<_>>()));
        let policy_scope = PolicyScope {
            project_id: Some(session.project_id.clone()),
            mode: Some(session.mode.clone()),
            agent_profile: session.agent_profile.clone(),
            session_id: Some(session.id.clone()),
        };
        let effective_scope = EffectiveScope {
            project_id: Some(session.project_id.clone()),
            mode: Some(session.mode.clone()),
            agent_profile: session.agent_profile.clone(),
            session_id: Some(session.id.clone()),
        };
        let (provider, protocol) = self.provider_identity();
        ToolExecutionRequest {
            session_id: session.id.clone(),
            cwd: state.cwd.clone(),
            run_id: meta.run_id.to_owned(),
            turn_id: meta.turn_id.to_owned(),
            call_index: ticket.call_index,
            call: call.clone(),
            policy_scope,
            effective_scope,
            controller_epoch: session
                .controller
                .as_ref()
                .map(|controller| controller.lease_epoch),
            allowed_tools,
            tool_activation: Arc::clone(&state.tool_activation),
            delegation_depth: session.delegation_depth,
            settings: Arc::clone(&state.settings),
            current_model_policy: Some(state.current_model_policy()),
            provider,
            protocol,
        }
    }
}

fn pending_tool_calls(state: &LoopState<'_>) -> Vec<ProviderToolCall> {
    state
        .pending_tool_calls
        .iter()
        .filter(|pending| !state.completed_tool_calls.contains(&pending.id))
        .cloned()
        .collect()
}
