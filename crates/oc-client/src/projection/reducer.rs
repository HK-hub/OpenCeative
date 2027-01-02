//! 会话投影 reducer：`ClientEvent` → 状态迁移与脏标记。

use oc_protocol::{Event, EventKind, TransientEvent};

use super::{
    ActiveTurn, SessionProjection, StreamingDraft, ToolCallDraft, ToolCallStatus, TranscriptItem,
};
use crate::events::ClientEvent;

/// 投影脏标记；客户端据此决定需要重绘或发起对账 RPC。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ProjectionDirty {
    /// 转录内容变化。
    pub transcript: bool,
    /// 流式草稿变化。
    pub streaming: bool,
    /// 会话元数据变化。
    pub session: bool,
    /// 待处理审批可能变化（应刷新 `approval.list`）。
    pub approvals: bool,
    /// 待回答问题可能变化（应刷新 `question.list`）。
    pub questions: bool,
    /// Inbox 可能变化。
    pub inbox: bool,
    /// Todo 可能变化。
    pub todos: bool,
    /// Goal 可能变化。
    pub goal: bool,
    /// 上下文与 token 用量变化。
    pub usage: bool,
    /// 事件流失步，需要以快照重建。
    pub resync: bool,
}

impl ProjectionDirty {
    /// 是否有任何变化。
    pub fn any(self) -> bool {
        self.transcript
            || self.streaming
            || self.session
            || self.approvals
            || self.questions
            || self.inbox
            || self.todos
            || self.goal
            || self.usage
            || self.resync
    }
}

impl SessionProjection {
    /// 应用一个客户端事件并返回脏标记。
    pub fn apply(&mut self, event: ClientEvent) -> ProjectionDirty {
        match event {
            ClientEvent::Persistent(event) => self.apply_persistent(event),
            ClientEvent::Delta(delta) => {
                self.apply_delta(&delta.turn_id, &delta.run_id, delta.seq, delta.event)
            }
            ClientEvent::Desync { .. } => {
                self.streaming.clear();
                self.active_turn = None;
                ProjectionDirty {
                    streaming: true,
                    resync: true,
                    ..ProjectionDirty::default()
                }
            }
        }
    }

    fn apply_persistent(&mut self, event: Event) -> ProjectionDirty {
        if event.seq <= self.last_seq {
            return ProjectionDirty::default();
        }
        if let Some(session) = &self.session
            && session.id != event.session_id
        {
            return ProjectionDirty::default();
        }
        self.last_seq = event.seq;
        let payload = event.payload.clone();
        let mut dirty = ProjectionDirty::default();
        match event.kind {
            EventKind::TurnStarted => {
                let run_id = payload_str(&payload, "run_id").unwrap_or_default();
                let turn_id = payload_str(&payload, "turn_id").unwrap_or_default();
                self.active_turn = Some(ActiveTurn {
                    run_id: run_id.to_owned(),
                    turn_id: turn_id.to_owned(),
                });
                self.streaming.clear();
                dirty.streaming = true;
            }
            EventKind::StepStarted => {
                if let Some(model) = payload_str(&payload, "model")
                    && !model.trim().is_empty()
                {
                    self.usage.last_model = Some(model.to_owned());
                    dirty.usage = true;
                }
            }
            EventKind::StepEnded => {
                let mut changed = false;
                if let Some(input) = payload_u64(&payload, "input_tokens") {
                    self.usage.last_context_tokens = input;
                    self.usage.input_tokens_total =
                        self.usage.input_tokens_total.saturating_add(input);
                    changed = true;
                }
                if let Some(output) = payload_u64(&payload, "output_tokens") {
                    self.usage.output_tokens_total =
                        self.usage.output_tokens_total.saturating_add(output);
                    changed = true;
                }
                if let Some(cache_read) = payload_u64(&payload, "cache_read_tokens") {
                    self.usage.cache_read_tokens_total = self
                        .usage
                        .cache_read_tokens_total
                        .saturating_add(cache_read);
                    changed = true;
                }
                if let Some(cache_write) = payload_u64(&payload, "cache_write_tokens") {
                    self.usage.cache_write_tokens_total = self
                        .usage
                        .cache_write_tokens_total
                        .saturating_add(cache_write);
                    changed = true;
                }
                dirty.usage = changed;
            }
            EventKind::AssistantMessage => {
                let content = payload_str(&payload, "content").unwrap_or_default();
                self.transcript.push(TranscriptItem::Assistant {
                    id: format!("assistant-{}", event.seq),
                    content: content.to_owned(),
                });
                self.streaming.clear();
                dirty.transcript = true;
                dirty.streaming = true;
            }
            EventKind::ToolCallStarted => {
                let call_id = payload_str(&payload, "tool_call_id").unwrap_or_default();
                let name = payload_str(&payload, "tool_name").unwrap_or_default();
                let arguments = self
                    .streaming
                    .tool_calls
                    .iter()
                    .find(|draft| draft.call_id == call_id)
                    .map(|draft| draft.arguments.clone())
                    .unwrap_or_default();
                self.upsert_tool(call_id, name, arguments, ToolCallStatus::Running, None);
                dirty.transcript = true;
            }
            EventKind::ToolCallCompleted => {
                let call_id = payload_str(&payload, "tool_call_id").unwrap_or_default();
                let name = payload_str(&payload, "tool_name").unwrap_or_default();
                let status = payload_str(&payload, "status").unwrap_or("ok");
                let arguments = payload_str(&payload, "arguments")
                    .unwrap_or_default()
                    .to_owned();
                let result = payload_str(&payload, "output").map(str::to_owned);
                self.upsert_tool(
                    call_id,
                    name,
                    arguments,
                    ToolCallStatus::parse(status),
                    result,
                );
                dirty.transcript = true;
            }
            EventKind::TurnCompleted => {
                self.active_turn = None;
                self.streaming.clear();
                dirty.streaming = true;
                dirty.transcript = true;
            }
            EventKind::TurnFailed => {
                let reason = payload_str(&payload, "reason")
                    .unwrap_or("unknown")
                    .to_owned();
                self.active_turn = None;
                self.streaming.clear();
                self.transcript.push(TranscriptItem::Error { text: reason });
                dirty.streaming = true;
                dirty.transcript = true;
            }
            EventKind::TurnCancelled => {
                self.active_turn = None;
                self.streaming.clear();
                self.transcript.push(TranscriptItem::Notice {
                    text: "已取消当前 turn".to_owned(),
                });
                dirty.streaming = true;
                dirty.transcript = true;
            }
            EventKind::ContextCompacted => {
                self.transcript.push(TranscriptItem::Notice {
                    text: "上下文已压缩".to_owned(),
                });
                dirty.transcript = true;
            }
            EventKind::RecoveryAttempted => {
                self.transcript.push(TranscriptItem::Notice {
                    text: "已执行错误恢复".to_owned(),
                });
                dirty.transcript = true;
            }
            EventKind::ApprovalRequested | EventKind::ApprovalResolved => {
                dirty.approvals = true;
            }
            EventKind::QuestionRequested | EventKind::QuestionResolved => {
                dirty.questions = true;
            }
            EventKind::InboxEnqueued
            | EventKind::InboxUpdated
            | EventKind::InboxDelivered
            | EventKind::InboxCancelled
            | EventKind::InboxPaused
            | EventKind::InboxResumed => {
                dirty.inbox = true;
            }
            EventKind::TodoUpdated => dirty.todos = true,
            EventKind::GoalUpdated | EventKind::GoalCleared => dirty.goal = true,
            EventKind::SessionUpdated => {
                self.apply_session_updated(&payload);
                dirty.session = true;
            }
            _ => {}
        }
        dirty
    }

    fn apply_delta(
        &mut self,
        turn_id: &str,
        run_id: &str,
        _seq: u64,
        event: TransientEvent,
    ) -> ProjectionDirty {
        if let Some((current_run, current_turn)) = self.streaming.turn_key()
            && (current_run != run_id || current_turn != turn_id)
        {
            self.streaming.clear();
        }
        if self.streaming.run_id.is_none() {
            self.streaming.run_id = Some(run_id.to_owned());
            self.streaming.turn_id = Some(turn_id.to_owned());
        }
        let mut dirty = ProjectionDirty::default();
        match event {
            TransientEvent::ModelTextDelta { delta } => {
                self.streaming.text.push_str(&delta);
                dirty.streaming = true;
            }
            TransientEvent::ModelReasoningDelta { index, delta } => {
                if self.streaming.reasoning.len() <= index {
                    self.streaming.reasoning.resize(index + 1, String::new());
                }
                if let Some(slot) = self.streaming.reasoning.get_mut(index) {
                    slot.push_str(&delta);
                }
                dirty.streaming = true;
            }
            TransientEvent::ToolCallDelta {
                index,
                call_id,
                delta,
            } => {
                let position = self
                    .streaming
                    .tool_calls
                    .iter()
                    .position(|draft| draft.index == index);
                let position = match position {
                    Some(position) => position,
                    None => {
                        self.streaming.tool_calls.push(ToolCallDraft {
                            index,
                            call_id: call_id.clone(),
                            name: String::new(),
                            arguments: String::new(),
                        });
                        self.streaming.tool_calls.len() - 1
                    }
                };
                if let Some(draft) = self.streaming.tool_calls.get_mut(position) {
                    if draft.call_id.is_empty() {
                        draft.call_id = call_id;
                    }
                    draft.arguments.push_str(&delta);
                }
                dirty.streaming = true;
            }
            TransientEvent::StreamReset { .. } => {
                self.streaming = StreamingDraft::default();
                dirty.streaming = true;
            }
        }
        dirty
    }

    fn upsert_tool(
        &mut self,
        call_id: &str,
        name: &str,
        arguments: String,
        status: ToolCallStatus,
        result: Option<String>,
    ) {
        if let Some(TranscriptItem::Tool {
            name: existing_name,
            arguments: existing_arguments,
            status: existing_status,
            result: existing_result,
            ..
        }) = self.transcript.iter_mut().rev().find(|item| {
            matches!(item, TranscriptItem::Tool { call_id: existing, .. } if existing == call_id)
        }) {
            if !name.is_empty() {
                *existing_name = name.to_owned();
            }
            if !arguments.is_empty() {
                *existing_arguments = arguments;
            }
            *existing_status = status;
            if result.is_some() {
                *existing_result = result;
            }
            return;
        }
        self.transcript.push(TranscriptItem::Tool {
            call_id: call_id.to_owned(),
            name: name.to_owned(),
            arguments,
            result,
            status,
        });
    }

    fn apply_session_updated(&mut self, payload: &serde_json::Value) {
        let Some(session) = self.session.as_mut() else {
            return;
        };
        if let Some(title) = payload_str(payload, "title") {
            session.title = title.to_owned();
        }
        if let Some(mode) = payload_str(payload, "mode") {
            session.mode = mode.to_owned();
        }
        if let Some(profile) = payload.get("agent_profile") {
            session.agent_profile = profile.as_str().map(str::to_owned);
        }
        if let Some(dirs) = payload
            .get("additional_dirs")
            .and_then(|value| serde_json::from_value::<Vec<String>>(value.clone()).ok())
        {
            session.additional_dirs = dirs;
        }
    }
}

fn payload_str<'a>(payload: &'a serde_json::Value, key: &str) -> Option<&'a str> {
    payload.get(key).and_then(serde_json::Value::as_str)
}

fn payload_u64(payload: &serde_json::Value, key: &str) -> Option<u64> {
    payload.get(key).and_then(serde_json::Value::as_u64)
}
