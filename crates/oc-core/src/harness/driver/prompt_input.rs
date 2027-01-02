//! 驱动侧提示词输入解析：在 `spawn_blocking` 中调用端口，避免阻塞 Tokio。

use std::path::Path;
use std::sync::Arc;

use oc_protocol::MessageAttachment;

use crate::harness::error::HarnessError;
use crate::harness::prompt_input::{
    PromptInputRequest, PromptSkillActivation, ResolvedPromptInput,
};
use crate::harness::settings::HarnessSettings;

use super::loop_runner::ActiveSkillScope;
use super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    /// 在阻塞线程池中解析并材料化一次用户输入。
    pub(super) async fn resolve_prompt_input(
        &self,
        cwd: &Path,
        additional_dirs: &[std::path::PathBuf],
        settings: &HarnessSettings,
        text: String,
        attachments: Vec<MessageAttachment>,
    ) -> Result<ResolvedPromptInput, HarnessError> {
        let resolver = Arc::clone(&self.prompt_input);
        let request = PromptInputRequest {
            text,
            attachments,
            cwd: cwd.to_path_buf(),
            additional_dirs: additional_dirs.to_vec(),
            settings: settings.prompt_input,
        };
        tokio::task::spawn_blocking(move || resolver.resolve(request))
            .await
            .map_err(|error| HarnessError::Internal(format!("提示词输入解析任务失败：{error}")))?
            .map_err(HarnessError::PromptInput)
    }
}

/// 将解析出的 Skill 激活合并到 turn 作用域（同名只保留首次）。
pub(super) fn merge_active_skills(
    target: &mut Vec<ActiveSkillScope>,
    activations: Vec<PromptSkillActivation>,
) {
    for activation in activations {
        if target
            .iter()
            .any(|existing| existing.name == activation.name)
        {
            continue;
        }
        target.push(ActiveSkillScope {
            name: activation.name,
            allowed_tools: activation.allowed_tools,
            model: activation.model,
        });
    }
}
