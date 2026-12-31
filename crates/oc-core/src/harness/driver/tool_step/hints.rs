//! 工具结果后的状态副作用：指令目录提示、Skill 激活、失败恢复与运行预算检查。

use std::sync::Arc;

use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderToolCall;
use crate::harness::recovery::{FailureKind, RecoveryAction, RecoveryDecision, RecoveryReason};

use super::super::loop_runner::{ActiveSkillScope, LoopState};
use super::super::state_machine::StateMachineAgentLoop;
use super::instruction_hints;

impl StateMachineAgentLoop {
    pub(super) async fn activate_skill_if_loaded(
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
            state.active_skills.push(ActiveSkillScope {
                name: document.metadata.name,
                allowed_tools: document.metadata.allowed_tools,
                model: document.metadata.model,
            });
        }
    }

    pub(super) fn note_tool_outcome(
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

    pub(super) async fn record_instruction_hints(
        &self,
        state: &mut LoopState<'_>,
        arguments: &str,
    ) {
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

    pub(super) async fn finish_tool_outcome(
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
}
