//! Hook 测试公共夹具：作用域、会话与全覆盖事件上下文构造。

use serde_json::json;

use crate::harness::hooks::{
    CompactPayload, ConfigChangePayload, ContextPayload, EnvironmentPayload, FileChangedPayload,
    HookContext, HookEvent, HookScope, InstructionsPayload, ModelSwitchPayload,
    NotificationPayload, PermissionPayload, PromptPayload, SessionPayload, StepPayload,
    StopOutcome, TaskPayload, ToolBatchPayload, ToolPayload, TurnPayload, WorktreePayload,
};

pub(super) fn scope() -> HookScope {
    HookScope::new("s1", "run-1", "turn-1", "/workspace")
}

pub(super) fn session_for_scope_test() -> oc_protocol::Session {
    oc_protocol::Session {
        id: "s1".to_owned(),
        project_id: "p1".to_owned(),
        mode: "code".to_owned(),
        agent_profile: Some("review".to_owned()),
        title: "test".to_owned(),
        cwd: "/workspace".to_owned(),
        additional_dirs: Vec::new(),
        worktree: None,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

pub(super) fn context(event: HookEvent) -> HookContext {
    match event {
        HookEvent::SessionStart => HookContext::session_start(scope(), "start"),
        HookEvent::SessionReady => {
            HookContext::session_ready(scope(), SessionPayload::ready("test-model", "default", 0))
        }
        HookEvent::SessionEnd => HookContext::session_end(scope(), "end"),
        HookEvent::InstructionsLoaded => HookContext::instructions_loaded(
            scope(),
            InstructionsPayload {
                file_path: "/workspace/AGENTS.md".to_owned(),
                memory_type: "Project".to_owned(),
                load_reason: "session_start".to_owned(),
            },
        ),
        HookEvent::EnvironmentResolved => HookContext::environment_resolved(
            scope(),
            EnvironmentPayload {
                workspace: "/workspace".to_owned(),
                platform: "linux-x86_64".to_owned(),
                shell: "bash".to_owned(),
                date_utc: "2026-12-30".to_owned(),
                git_branch: None,
                git_dirty: None,
            },
        ),
        HookEvent::CwdChanged => HookContext::cwd_changed(scope(), "/old", "test"),
        HookEvent::ConfigChange => HookContext::config_change(
            scope(),
            ConfigChangePayload {
                source: "reload".to_owned(),
                generation: 1,
                restart_required: false,
            },
        ),
        HookEvent::UserPromptSubmit => HookContext::user_prompt(scope(), "检查项目"),
        HookEvent::TurnStart => HookContext::turn_start(
            scope(),
            TurnPayload {
                model: Some("test-model".to_owned()),
                from_inbox: false,
                top_level: true,
            },
        ),
        HookEvent::PreStep | HookEvent::StepStarted | HookEvent::StepEnded => {
            let payload = StepPayload::new(1, "test-model");
            match event {
                HookEvent::PreStep => HookContext::pre_step(scope(), payload),
                HookEvent::StepStarted => HookContext::step_started(scope(), payload),
                HookEvent::StepEnded => HookContext::step_ended(scope(), payload),
                _ => unreachable!("仅匹配 Step 事件"),
            }
        }
        HookEvent::PromptAssemble => HookContext::prompt_assemble(
            scope(),
            PromptPayload {
                template: "default".to_owned(),
                ..PromptPayload::default()
            },
        ),
        HookEvent::PromptAssembled => HookContext::prompt_assembled(
            scope(),
            PromptPayload {
                template: "default".to_owned(),
                prompt_chars: 128,
                ..PromptPayload::default()
            },
        ),
        HookEvent::ContextReady => HookContext::context_ready(scope(), ContextPayload::default()),
        HookEvent::ModelResolved => HookContext::model_resolved(scope(), Default::default()),
        HookEvent::PreModelSwitch => HookContext::pre_model_switch(
            scope(),
            ModelSwitchPayload {
                from_model: "a".to_owned(),
                to_model: "b".to_owned(),
                reason: "overloaded".to_owned(),
                source: "auto".to_owned(),
            },
        ),
        HookEvent::PostModelSwitch => HookContext::post_model_switch(
            scope(),
            ModelSwitchPayload {
                from_model: "a".to_owned(),
                to_model: "b".to_owned(),
                reason: "overloaded".to_owned(),
                source: "auto".to_owned(),
            },
        ),
        HookEvent::PreModelRequest => HookContext::pre_model_request(scope(), Default::default()),
        HookEvent::PostModelRequest => HookContext::post_model_request(scope(), Default::default()),
        HookEvent::RequestFinish => HookContext::request_finish(scope(), Default::default()),
        HookEvent::ModelRequestFailed => {
            HookContext::model_request_failed(scope(), Default::default())
        }
        HookEvent::PreToolUse => HookContext::tool_pre(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})),
        ),
        HookEvent::PostToolUse => HookContext::tool_post(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})).with_output("内容", None),
        ),
        HookEvent::PostToolUseFailure => HookContext::tool_post_failure(
            scope(),
            ToolPayload::new("read_file", json!({"path": "a.txt"})).with_error("失败", None),
        ),
        HookEvent::PostToolBatch => HookContext::tool_batch(scope(), ToolBatchPayload::default()),
        HookEvent::PermissionRequest => HookContext::permission_request(
            scope(),
            PermissionPayload {
                tool_name: "read_file".to_owned(),
                tool_input: json!({"path": "a.txt"}),
                ..PermissionPayload::default()
            },
        ),
        HookEvent::PermissionDenied => HookContext::permission_denied(
            scope(),
            PermissionPayload {
                tool_name: "write_file".to_owned(),
                tool_input: json!({"path": "a.txt"}),
                reason: Some("策略拒绝".to_owned()),
                ..PermissionPayload::default()
            },
        ),
        HookEvent::FileChanged => HookContext::file_changed(
            scope(),
            FileChangedPayload {
                path: "a.txt".to_owned(),
                operation: "write".to_owned(),
                tool: "write_file".to_owned(),
                ..FileChangedPayload::default()
            },
        ),
        HookEvent::PreCompact => HookContext::compact_pre(scope(), "manual"),
        HookEvent::PostCompact => HookContext::compact_post(scope(), CompactPayload::new("manual")),
        HookEvent::TaskCreated => HookContext::task_created(
            scope(),
            TaskPayload {
                subject: "检查项目".to_owned(),
                ..TaskPayload::default()
            },
        ),
        HookEvent::TaskCompleted => HookContext::task_completed(
            scope(),
            TaskPayload {
                task_id: Some("task-1".to_owned()),
                subject: "检查项目".to_owned(),
                status: Some("completed".to_owned()),
                ..TaskPayload::default()
            },
        ),
        HookEvent::WorktreeCreate => HookContext::worktree_create(
            scope(),
            WorktreePayload {
                name: "wt-1".to_owned(),
                ..WorktreePayload::default()
            },
        ),
        HookEvent::WorktreeRemove => HookContext::worktree_remove(
            scope(),
            WorktreePayload {
                name: "wt-1".to_owned(),
                discard_changes: Some(false),
                ..WorktreePayload::default()
            },
        ),
        HookEvent::Notification => HookContext::notification(
            scope(),
            NotificationPayload {
                kind: "background_task".to_owned(),
                message: "后台任务完成".to_owned(),
                session_id: Some("s1".to_owned()),
            },
        ),
        HookEvent::Stop => {
            HookContext::stop(scope(), StopOutcome::Completed, Some("完成".into()), false)
        }
        HookEvent::StopFailure => HookContext::stop_failure(scope(), "provider_error"),
        HookEvent::Interrupt => HookContext::interrupt(scope()),
        HookEvent::SubagentStart => {
            HookContext::subagent_start(scope(), "child-1", Some("explore".to_owned()), None, None)
        }
        HookEvent::SubagentStop => {
            HookContext::subagent_stop(scope(), "child-1", Some("explore".to_owned()), "completed")
        }
    }
}
