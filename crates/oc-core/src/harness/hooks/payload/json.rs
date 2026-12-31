//! Hook 负载到命令 Hook JSON 的字段映射。

use serde_json::{Map, Value};

use super::HookPayload;
use super::extended::{
    ConfigChangePayload, FileChangedPayload, InstructionsPayload, ModelSwitchPayload,
    NotificationPayload, TaskPayload, WorktreePayload,
};
use super::structures::{
    CompactPayload, ContextPayload, CwdPayload, EnvironmentPayload, ModelPayload,
    PermissionPayload, PromptPayload, SessionPayload, StepPayload, StopPayload, SubagentPayload,
    ToolBatchPayload, ToolPayload, TurnPayload, UserPromptPayload,
};

pub(super) fn write(payload: &HookPayload, object: &mut Map<String, Value>) {
    match payload {
        HookPayload::Session(payload) => write_session(payload, object),
        HookPayload::Instructions(payload) => write_instructions(payload, object),
        HookPayload::Environment(payload) => write_environment(payload, object),
        HookPayload::Cwd(payload) => write_cwd(payload, object),
        HookPayload::ConfigChange(payload) => write_config_change(payload, object),
        HookPayload::Turn(payload) => write_turn(payload, object),
        HookPayload::Step(payload) => write_step(payload, object),
        HookPayload::UserPrompt(payload) => write_user_prompt(payload, object),
        HookPayload::Prompt(payload) => write_prompt(payload, object),
        HookPayload::Model(payload) => write_model(payload, object),
        HookPayload::ModelSwitch(payload) => write_model_switch(payload, object),
        HookPayload::Context(payload) => write_context(payload, object),
        HookPayload::Tool(payload) => write_tool(payload, object),
        HookPayload::ToolBatch(payload) => write_tool_batch(payload, object),
        HookPayload::Permission(payload) => write_permission(payload, object),
        HookPayload::FileChanged(payload) => write_file_changed(payload, object),
        HookPayload::Compact(payload) => write_compact(payload, object),
        HookPayload::Task(payload) => write_task(payload, object),
        HookPayload::Worktree(payload) => write_worktree(payload, object),
        HookPayload::Notification(payload) => write_notification(payload, object),
        HookPayload::Stop(payload) => write_stop(payload, object),
        HookPayload::Subagent(payload) => write_subagent(payload, object),
    }
}

fn insert_str(object: &mut Map<String, Value>, key: &str, value: Option<&str>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), Value::String(value.to_owned()));
    }
}

fn insert_bool(object: &mut Map<String, Value>, key: &str, value: Option<bool>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), Value::Bool(value));
    }
}

fn insert_u64(object: &mut Map<String, Value>, key: &str, value: Option<u64>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), Value::from(value));
    }
}

fn insert_usize(object: &mut Map<String, Value>, key: &str, value: Option<usize>) {
    if let Some(value) = value {
        object.insert(key.to_owned(), Value::from(value as u64));
    }
}

fn write_session(payload: &SessionPayload, object: &mut Map<String, Value>) {
    insert_str(object, "source", payload.source.as_deref());
    insert_str(object, "reason", payload.reason.as_deref());
    insert_str(object, "model", payload.model.as_deref());
    insert_str(object, "template", payload.template.as_deref());
    insert_str(object, "platform", payload.platform.as_deref());
    insert_str(object, "shell", payload.shell.as_deref());
    insert_str(object, "git_branch", payload.git_branch.as_deref());
    insert_bool(object, "git_dirty", payload.git_dirty);
    insert_usize(object, "tool_count", payload.tool_count);
}

fn write_instructions(payload: &InstructionsPayload, object: &mut Map<String, Value>) {
    insert_str(object, "file_path", Some(payload.file_path.as_str()));
    insert_str(object, "memory_type", Some(payload.memory_type.as_str()));
    insert_str(object, "load_reason", Some(payload.load_reason.as_str()));
}

fn write_environment(payload: &EnvironmentPayload, object: &mut Map<String, Value>) {
    insert_str(object, "workspace", Some(payload.workspace.as_str()));
    insert_str(object, "platform", Some(payload.platform.as_str()));
    insert_str(object, "shell", Some(payload.shell.as_str()));
    insert_str(object, "date_utc", Some(payload.date_utc.as_str()));
    insert_str(object, "git_branch", payload.git_branch.as_deref());
    insert_bool(object, "git_dirty", payload.git_dirty);
}

fn write_cwd(payload: &CwdPayload, object: &mut Map<String, Value>) {
    insert_str(object, "previous_cwd", Some(payload.previous_cwd.as_str()));
    insert_str(object, "reason", Some(payload.reason.as_str()));
}

fn write_config_change(payload: &ConfigChangePayload, object: &mut Map<String, Value>) {
    insert_str(object, "source", Some(payload.source.as_str()));
    insert_u64(object, "generation", Some(payload.generation));
    object.insert(
        "restart_required".to_owned(),
        Value::Bool(payload.restart_required),
    );
}

fn write_turn(payload: &TurnPayload, object: &mut Map<String, Value>) {
    insert_str(object, "model", payload.model.as_deref());
    object.insert("from_inbox".to_owned(), Value::Bool(payload.from_inbox));
    object.insert("top_level".to_owned(), Value::Bool(payload.top_level));
}

fn write_step(payload: &StepPayload, object: &mut Map<String, Value>) {
    insert_u64(object, "step", Some(u64::from(payload.step)));
    insert_str(object, "model", Some(payload.model.as_str()));
    insert_str(object, "status", payload.status.as_deref());
    insert_str(object, "outcome", payload.outcome.as_deref());
}

fn write_user_prompt(payload: &UserPromptPayload, object: &mut Map<String, Value>) {
    insert_str(object, "prompt", Some(payload.prompt.as_str()));
    insert_usize(object, "attachment_count", Some(payload.attachment_count));
}

fn write_prompt(payload: &PromptPayload, object: &mut Map<String, Value>) {
    insert_str(object, "template", Some(payload.template.as_str()));
    insert_str(object, "mode", Some(payload.mode.as_str()));
    insert_str(object, "identity", Some(payload.identity.as_str()));
    insert_str(object, "workspace", Some(payload.workspace.as_str()));
    insert_usize(object, "prompt_chars", Some(payload.prompt_chars));
    insert_usize(
        object,
        "injected_context_count",
        Some(payload.injected_context_count),
    );
    insert_usize(object, "tool_count", Some(payload.tool_count));
}

fn write_model(payload: &ModelPayload, object: &mut Map<String, Value>) {
    insert_str(object, "model", Some(payload.model.as_str()));
    insert_str(object, "provider", payload.provider.as_deref());
    insert_str(object, "protocol", payload.protocol.as_deref());
    insert_str(
        object,
        "requested_model",
        payload.requested_model.as_deref(),
    );
    insert_str(
        object,
        "selection_source",
        payload.selection_source.as_deref(),
    );
    insert_usize(object, "message_count", payload.message_count);
    insert_usize(object, "tool_count", payload.tool_count);
    insert_u64(object, "estimated_tokens", payload.estimated_tokens);
    insert_str(object, "finish_reason", payload.finish_reason.as_deref());
    insert_u64(object, "input_tokens", payload.input_tokens);
    insert_u64(object, "output_tokens", payload.output_tokens);
    insert_usize(object, "tool_call_count", payload.tool_call_count);
    insert_u64(object, "latency_ms", payload.latency_ms);
    insert_str(object, "error_code", payload.error_code.as_deref());
    insert_usize(object, "content_chars", payload.content_chars);
}

fn write_model_switch(payload: &ModelSwitchPayload, object: &mut Map<String, Value>) {
    insert_str(object, "from_model", Some(payload.from_model.as_str()));
    insert_str(object, "to_model", Some(payload.to_model.as_str()));
    insert_str(object, "reason", Some(payload.reason.as_str()));
    insert_str(object, "source", Some(payload.source.as_str()));
}

fn write_context(payload: &ContextPayload, object: &mut Map<String, Value>) {
    insert_usize(object, "message_count", Some(payload.message_count));
    insert_usize(object, "tool_count", Some(payload.tool_count));
    insert_usize(
        object,
        "deferred_tool_count",
        Some(payload.deferred_tool_count),
    );
    insert_u64(object, "estimated_tokens", Some(payload.estimated_tokens));
    object.insert(
        "compaction_applied".to_owned(),
        Value::Bool(payload.compaction_applied),
    );
    insert_usize(object, "memory_count", Some(payload.memory_count));
    insert_usize(object, "skill_count", Some(payload.skill_count));
}

fn write_tool(payload: &ToolPayload, object: &mut Map<String, Value>) {
    insert_str(object, "tool_name", Some(payload.tool_name.as_str()));
    object.insert("tool_input".to_owned(), payload.tool_input.clone());
    insert_str(object, "tool_use_id", payload.tool_use_id.as_deref());
    insert_u64(object, "call_index", payload.call_index.map(u64::from));
    insert_str(object, "tool_output", payload.tool_output.as_deref());
    insert_str(object, "error", payload.error.as_deref());
    insert_u64(object, "duration_ms", payload.duration_ms);
}

fn write_tool_batch(payload: &ToolBatchPayload, object: &mut Map<String, Value>) {
    let calls: Vec<Value> = payload
        .tool_calls
        .iter()
        .map(|call| {
            let mut item = Map::new();
            insert_str(&mut item, "tool_name", Some(call.tool_name.as_str()));
            item.insert("tool_input".to_owned(), call.tool_input.clone());
            insert_str(&mut item, "tool_use_id", Some(call.tool_use_id.as_str()));
            item.insert("is_error".to_owned(), Value::Bool(call.is_error));
            insert_str(&mut item, "tool_output", call.tool_output.as_deref());
            Value::Object(item)
        })
        .collect();
    object.insert("tool_calls".to_owned(), Value::Array(calls));
}

fn write_permission(payload: &PermissionPayload, object: &mut Map<String, Value>) {
    insert_str(object, "tool_name", Some(payload.tool_name.as_str()));
    object.insert("tool_input".to_owned(), payload.tool_input.clone());
    insert_str(object, "tool_use_id", payload.tool_use_id.as_deref());
    insert_str(object, "risk", Some(payload.risk.as_str()));
    insert_str(object, "summary", Some(payload.summary.as_str()));
    insert_str(object, "decision", payload.decision.as_deref());
    insert_str(object, "reason", payload.reason.as_deref());
}

fn write_file_changed(payload: &FileChangedPayload, object: &mut Map<String, Value>) {
    insert_str(object, "path", Some(payload.path.as_str()));
    insert_str(object, "previous_path", payload.previous_path.as_deref());
    insert_str(object, "operation", Some(payload.operation.as_str()));
    insert_str(object, "tool", Some(payload.tool.as_str()));
    insert_str(object, "tool_use_id", payload.tool_use_id.as_deref());
}

fn write_compact(payload: &CompactPayload, object: &mut Map<String, Value>) {
    insert_str(object, "trigger", Some(payload.trigger.as_str()));
    insert_u64(object, "tokens_before", payload.tokens_before);
    insert_str(object, "summary", payload.summary.as_deref());
    insert_u64(object, "input_tokens", payload.input_tokens);
    insert_u64(object, "output_tokens", payload.output_tokens);
}

fn write_task(payload: &TaskPayload, object: &mut Map<String, Value>) {
    insert_str(object, "task_id", payload.task_id.as_deref());
    insert_str(object, "subject", Some(payload.subject.as_str()));
    insert_str(object, "description", payload.description.as_deref());
    object.insert(
        "blocked_by".to_owned(),
        Value::Array(
            payload
                .blocked_by
                .iter()
                .map(|item| Value::String(item.clone()))
                .collect(),
        ),
    );
    insert_str(object, "status", payload.status.as_deref());
    insert_u64(object, "revision", payload.revision);
}

fn write_worktree(payload: &WorktreePayload, object: &mut Map<String, Value>) {
    insert_str(object, "name", Some(payload.name.as_str()));
    insert_str(object, "path", payload.path.as_deref());
    insert_str(object, "branch", payload.branch.as_deref());
    insert_str(object, "task_id", payload.task_id.as_deref());
    insert_bool(object, "discard_changes", payload.discard_changes);
}

fn write_notification(payload: &NotificationPayload, object: &mut Map<String, Value>) {
    insert_str(object, "kind", Some(payload.kind.as_str()));
    insert_str(object, "message", Some(payload.message.as_str()));
    insert_str(object, "session_id", payload.session_id.as_deref());
}

fn write_stop(payload: &StopPayload, object: &mut Map<String, Value>) {
    insert_str(object, "outcome", Some(payload.outcome.as_str()));
    insert_str(
        object,
        "last_assistant_message",
        payload.last_assistant_message.as_deref(),
    );
    object.insert(
        "stop_hook_active".to_owned(),
        Value::Bool(payload.stop_hook_active),
    );
    insert_str(object, "error_code", payload.error_code.as_deref());
}

fn write_subagent(payload: &SubagentPayload, object: &mut Map<String, Value>) {
    insert_str(
        object,
        "child_session_id",
        Some(payload.child_session_id.as_str()),
    );
    insert_str(object, "profile", payload.profile.as_deref());
    insert_str(object, "model", payload.model.as_deref());
    insert_str(object, "parent_model", payload.parent_model.as_deref());
    insert_str(object, "outcome", payload.outcome.as_deref());
}
