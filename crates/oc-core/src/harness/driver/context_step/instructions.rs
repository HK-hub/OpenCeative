//! 指令加载 Hook 发射：按 turn 内文件去重触发 `InstructionsLoaded`。

use crate::harness::context::ProjectInstructions;
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookEvent, HookPayload, InstructionsPayload};

use super::super::hook_events::hook_blocked;
use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(super) async fn emit_instructions_loaded(
        &self,
        state: &mut LoopState<'_>,
        instructions: &ProjectInstructions,
        reason: &str,
    ) -> Result<(), HarnessError> {
        if instructions.documents.is_empty() {
            return Ok(());
        }
        let first_emission = state.emitted_instruction_paths.is_empty();
        let load_reason = if reason == "compact" {
            "compact"
        } else if first_emission {
            "session_start"
        } else {
            "nested_traversal"
        };
        let mut newly_loaded = Vec::new();
        for document in &instructions.documents {
            if state
                .emitted_instruction_paths
                .insert(document.path.clone())
            {
                newly_loaded.push(document.path.clone());
            }
        }
        for path in newly_loaded {
            let memory_type = if path.contains(".opencreative") {
                "User"
            } else {
                "Project"
            };
            let payload = InstructionsPayload {
                file_path: path,
                memory_type: memory_type.to_owned(),
                load_reason: load_reason.to_owned(),
            };
            let outcome = self
                .inject_hook(
                    state,
                    HookEvent::InstructionsLoaded,
                    HookPayload::Instructions(payload),
                )
                .await;
            if let Some(error) = hook_blocked(HookEvent::InstructionsLoaded, &outcome) {
                return Err(error);
            }
        }
        Ok(())
    }
}
