//! 模型步上下文编排：每步 Turn Packet 装配、阈值压缩、溢出恢复与压缩计费。
//!
//! 每个模型步重新装配模型可见快照：基础系统提示词 + Hook 注入上下文、
//! 记忆/技能片段、压缩摘要、对话消息（含后台/定时/团队注入通知）与动态工具池；
//! 同一份快照用于 token 估算、压缩策略、精确计数与最终 Provider 请求。
//!
//! - `prompt`：系统提示词装配与上下文投影；
//! - `compaction`：阈值压缩、溢出恢复与压缩计费。

mod background;
mod compaction;
mod instructions;
mod load;
mod prompt;

pub(super) use background::BackgroundCompaction;

use std::sync::Arc;

use oc_protocol::{Compaction, MessageNode, SessionGoal, TodoItem};
use tokio::sync::watch;

use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::CompactionSignal;
use crate::harness::context::{
    ContextBudgetInput, ContextProjection, EnvironmentContext, ProjectInstructions,
};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{
    ContextPayload, EnvironmentPayload, HookEvent, HookPayload, PromptPayload,
};
use crate::harness::memory::MemorySnippet;
use crate::harness::provider::{ProviderError, ToolDefinition};
use crate::harness::skills::SkillMetadata;
use crate::harness::tools::StepToolCatalog;

use super::hook_events::{hook_blocked, push_hook_context};
use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;

const TOKEN_COUNT_EXACT_METRIC: &str = "token.count.exact";
const TOKEN_COUNT_FALLBACK_METRIC: &str = "token.count.fallback";

pub(super) struct ModelContext {
    pub(super) messages: Vec<MessageNode>,
    pub(super) compaction: Option<Compaction>,
    pub(super) tools: Vec<ToolDefinition>,
    pub(super) tool_catalog: Arc<StepToolCatalog>,
    pub(super) deferred_tool_count: usize,
    pub(super) memory: Vec<MemorySnippet>,
    pub(super) skills: Vec<SkillMetadata>,
    pub(super) omitted_skills: usize,
    pub(super) instructions: ProjectInstructions,
    pub(super) environment: EnvironmentContext,
    pub(super) todos: Vec<TodoItem>,
    pub(super) goal: Option<SessionGoal>,
}

/// 单个模型步捕获的上下文统计（用于 StepStarted 事件与观测）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct StepContextStats {
    pub(super) message_count: usize,
    pub(super) tool_count: usize,
    pub(super) deferred_tool_count: usize,
    pub(super) estimated_tokens: u64,
    pub(super) compaction_applied: bool,
    pub(super) memory_count: usize,
    pub(super) skill_count: usize,
}

/// 单个模型步的 Turn Packet：系统提示词、上下文投影与动态工具池。
pub(super) struct ModelTurnPacket {
    pub(super) projection: ContextProjection,
    pub(super) tools: Vec<ToolDefinition>,
    pub(super) system_prompt: String,
    pub(super) tool_catalog: Arc<StepToolCatalog>,
    pub(super) stats: StepContextStats,
}

impl StateMachineAgentLoop {
    /// 准备模型上下文；每个模型步重新渲染系统提示词并按触发策略压缩一次。
    pub(super) async fn prepare_model_context(
        &self,
        state: &mut LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Result<ModelTurnPacket, HarnessError> {
        let absorbed = self.absorb_background_compaction(state, None).await?;
        let mut context = self.load_model_context(state).await?;
        self.emit_instructions_loaded(state, &context.instructions, "nested_traversal")
            .await?;
        self.emit_environment_event(state, &context.environment)
            .await;
        let (system_prompt, _) = self.prepare_prompt_context(state, &context).await?;
        let mut projection = self.project_context(&context, &system_prompt);
        let mut estimated_tokens = self
            .exact_or_estimated_tokens(
                state,
                &projection,
                &context.tools,
                &system_prompt,
                cancel.clone(),
            )
            .await?;
        let model = state.effective_model().to_owned();
        let budget = self.budget_planner.plan(ContextBudgetInput {
            capabilities: &self.provider.capabilities(&model),
            configured_context_window_tokens: state.settings.context_window_tokens,
            configured_reserve_tokens: state.settings.reserve_tokens,
            estimated_tokens,
        });
        let signal = CompactionSignal::BeforeModelRequest {
            estimated_tokens,
            input_limit_tokens: budget.input_limit_tokens,
        };
        let trigger = state
            .settings
            .auto_compact
            .then(|| self.compaction_trigger.evaluate(signal))
            .flatten();
        let mut compaction_applied = absorbed;
        if let Some(reason) = trigger {
            if state.settings.background_compaction {
                self.start_background_compaction(
                    state,
                    reason,
                    &system_prompt,
                    context.tools.clone(),
                    cancel.clone(),
                )
                .await?;
            } else {
                compaction_applied = self
                    .compact_context(state, &mut context, reason, cancel.clone(), &system_prompt)
                    .await?;
                if compaction_applied {
                    projection = self.project_context(&context, &system_prompt);
                    estimated_tokens = self
                        .exact_or_estimated_tokens(
                            state,
                            &projection,
                            &context.tools,
                            &system_prompt,
                            cancel,
                        )
                        .await?;
                }
            }
        }
        let packet = self.model_packet(
            &context,
            system_prompt.clone(),
            projection,
            estimated_tokens,
            compaction_applied,
        );
        state.step_tools = Some(Arc::clone(&packet.tool_catalog));
        let payload = ContextPayload {
            message_count: packet.stats.message_count,
            tool_count: packet.stats.tool_count,
            deferred_tool_count: packet.stats.deferred_tool_count,
            estimated_tokens,
            compaction_applied,
            memory_count: packet.stats.memory_count,
            skill_count: packet.stats.skill_count,
        };
        let outcome = self
            .inject_hook(
                state,
                HookEvent::ContextReady,
                HookPayload::Context(payload),
            )
            .await;
        if let Some(error) = hook_blocked(HookEvent::ContextReady, &outcome) {
            return Err(error);
        }
        Ok(packet)
    }

    async fn emit_environment_event(
        &self,
        state: &mut LoopState<'_>,
        environment: &EnvironmentContext,
    ) {
        if state.environment_event_emitted {
            return;
        }
        state.environment_event_emitted = true;
        let payload = EnvironmentPayload {
            workspace: environment.workspace.clone(),
            platform: environment.platform.clone(),
            shell: environment.shell.clone(),
            date_utc: environment.date_utc.clone(),
            git_branch: environment.git_branch.clone(),
            git_dirty: environment.git_dirty,
        };
        let _ = self
            .inject_hook(
                state,
                HookEvent::EnvironmentResolved,
                HookPayload::Environment(payload),
            )
            .await;
    }

    async fn prepare_prompt_context(
        &self,
        state: &mut LoopState<'_>,
        context: &ModelContext,
    ) -> Result<(String, Vec<String>), HarnessError> {
        let identity = state.settings.prompt_override.clone().unwrap_or_else(|| {
            state
                .settings
                .prompts
                .identity(&state.session.mode)
                .to_owned()
        });
        let payload = PromptPayload {
            template: state.settings.prompt_template.clone(),
            mode: state.session.mode.clone(),
            identity,
            workspace: state.cwd.display().to_string(),
            prompt_chars: 0,
            injected_context_count: state.hook_context.len(),
            tool_count: context.tools.len(),
        };
        let outcome = self
            .observe_hook(
                self.hook_scope(state),
                HookEvent::PromptAssemble,
                HookPayload::Prompt(payload.clone()),
            )
            .await;
        if let Some(error) = hook_blocked(HookEvent::PromptAssemble, &outcome) {
            return Err(error);
        }
        let extra = outcome.additional_context().to_vec();
        let system_prompt = self.assemble_system_prompt(state, context, &extra);
        let post_payload = PromptPayload {
            prompt_chars: system_prompt.chars().count(),
            injected_context_count: payload.injected_context_count + extra.len(),
            ..payload
        };
        let post_outcome = self
            .observe_hook(
                self.hook_scope(state),
                HookEvent::PromptAssembled,
                HookPayload::Prompt(post_payload),
            )
            .await;
        if let Some(error) = hook_blocked(HookEvent::PromptAssembled, &post_outcome) {
            return Err(error);
        }
        push_hook_context(state, post_outcome.additional_context());
        Ok((system_prompt, extra))
    }

    async fn exact_or_estimated_tokens(
        &self,
        state: &LoopState<'_>,
        projection: &ContextProjection,
        tools: &[ToolDefinition],
        system_prompt: &str,
        cancel: watch::Receiver<bool>,
    ) -> Result<u64, HarnessError> {
        if !state.settings.exact_token_counting {
            return Ok(projection.estimated_tokens);
        }
        let request = self.chat_request(state, projection.clone(), tools.to_vec(), system_prompt);
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        match tokio::time::timeout(remaining, self.provider.count_tokens(request, cancel)).await {
            Ok(Ok(count)) => {
                self.telemetry.counter(TOKEN_COUNT_EXACT_METRIC, 1, &[]);
                Ok(count.input_tokens)
            }
            Ok(Err(ProviderError::Cancelled)) => Err(HarnessError::Cancelled),
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "精确 token 计数失败，回退估算");
                self.telemetry.counter(TOKEN_COUNT_FALLBACK_METRIC, 1, &[]);
                Ok(projection.estimated_tokens)
            }
            Err(_) => {
                let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
                Err(BudgetExceeded::new(
                    BudgetKind::WallTimeMs,
                    budget.usage.elapsed_ms,
                    budget.limits.max_wall_time_ms,
                )
                .into())
            }
        }
    }

    /// Provider 返回上下文超限后，执行一次压缩并重新投影上下文。
    ///
    /// 返回 `Ok(None)` 表示自动压缩被关闭或压缩无进展；调用方必须保留
    /// 原始 `ContextOverflow` 错误，不得循环重试。
    pub(super) async fn recover_context_overflow(
        &self,
        state: &mut LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Result<Option<ModelTurnPacket>, HarnessError> {
        let reason = state.settings.auto_compact.then(|| {
            self.compaction_trigger
                .evaluate(CompactionSignal::ProviderOverflow)
        });
        let Some(reason) = reason.flatten() else {
            return Ok(None);
        };
        let absorbed = self.absorb_background_compaction(state, None).await?;
        let mut context = self.load_model_context(state).await?;
        self.emit_instructions_loaded(state, &context.instructions, "compact")
            .await?;
        let system_prompt = self.assemble_system_prompt(state, &context, &[]);
        let compacted = if absorbed {
            true
        } else {
            self.compact_context(state, &mut context, reason, cancel, &system_prompt)
                .await?
        };
        if !compacted {
            return Ok(None);
        }
        let projection = self.project_context(&context, &system_prompt);
        let estimated_tokens = projection.estimated_tokens;
        let packet = self.model_packet(&context, system_prompt, projection, estimated_tokens, true);
        state.step_tools = Some(Arc::clone(&packet.tool_catalog));
        Ok(Some(packet))
    }
}
