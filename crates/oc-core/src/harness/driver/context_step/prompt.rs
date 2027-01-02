//! 模型步系统提示词装配与上下文投影。

use std::sync::Arc;

use crate::harness::context::{ContextProjection, ContextRequest};
use crate::harness::prompts::{PromptAssemblyInput, apply_environment};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::{ModelContext, ModelTurnPacket};

impl StateMachineAgentLoop {
    /// 按会话模式装配本模型步系统提示词；显式覆盖（子代理/Agent 定义）优先。
    pub(super) fn assemble_system_prompt(
        &self,
        state: &LoopState<'_>,
        context: &ModelContext,
        extra_contexts: &[String],
    ) -> String {
        let base = match &state.settings.prompt_override {
            Some(prompt) => prompt.clone(),
            None => {
                let mut input = PromptAssemblyInput {
                    session_id: state.session.id.clone(),
                    mode: state.session.mode.clone(),
                    identity: state
                        .settings
                        .prompts
                        .identity(&state.session.mode)
                        .to_owned(),
                    style_template: state.settings.prompt_template.clone(),
                    assembly_template: state
                        .settings
                        .prompts
                        .assembly_template(&state.session.mode)
                        .to_owned(),
                    user_identity: state.settings.identity_prompt.clone(),
                    workspace: state.cwd.display().to_string(),
                    additional_dirs: state
                        .additional_dirs
                        .iter()
                        .map(|dir| dir.display().to_string())
                        .collect(),
                    platform: String::new(),
                    shell: String::new(),
                    date: String::new(),
                    git_branch: None,
                    git_dirty: None,
                    tools: context.tools.clone(),
                    deferred_tool_count: context.deferred_tool_count,
                    skills: context.skills.clone(),
                    omitted_skills: context.omitted_skills,
                    project_instructions: Some(context.instructions.clone()),
                };
                apply_environment(&mut input, &context.environment);
                self.prompt_assembler.assemble(&input).system_prompt
            }
        };
        let mut prompt = state.system_prompt(&base);
        let extras: Vec<&str> = extra_contexts
            .iter()
            .map(|context| context.trim())
            .filter(|context| !context.is_empty())
            .collect();
        if !extras.is_empty() {
            prompt.push_str(super::super::loop_runner::HOOK_CONTEXT_HEADER);
            prompt.push_str(&extras.join("\n\n"));
        }
        prompt
    }

    pub(super) fn project_context(
        &self,
        context: &ModelContext,
        system_prompt: &str,
    ) -> ContextProjection {
        self.context.assemble(&ContextRequest {
            system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
            omitted_skills: context.omitted_skills,
            project_instructions: Some(&context.instructions),
            environment: Some(&context.environment),
            todos: &context.todos,
            goal: context.goal.as_ref(),
        })
    }

    pub(super) fn model_packet(
        &self,
        context: &ModelContext,
        system_prompt: String,
        projection: ContextProjection,
        estimated_tokens: u64,
        compaction_applied: bool,
    ) -> ModelTurnPacket {
        ModelTurnPacket {
            stats: super::StepContextStats {
                message_count: projection.messages.len(),
                tool_count: context.tools.len(),
                deferred_tool_count: context.deferred_tool_count,
                estimated_tokens,
                compaction_applied,
                memory_count: context.memory.len(),
                skill_count: context.skills.len(),
            },
            projection,
            tools: context.tools.clone(),
            system_prompt,
            tool_catalog: Arc::clone(&context.tool_catalog),
        }
    }
}
