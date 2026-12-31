//! 模型步上下文编排：每步 Turn Packet 装配、阈值压缩、溢出恢复与压缩计费。
//!
//! 每个模型步重新装配模型可见快照：基础系统提示词 + Hook 注入上下文、
//! 记忆/技能片段、压缩摘要、对话消息（含后台/定时/团队注入通知）与动态工具池；
//! 同一份快照用于 token 估算、压缩策略、精确计数与最终 Provider 请求。
//!
//! - `prompt`：系统提示词装配与上下文投影；
//! - `compaction`：阈值压缩、溢出恢复与压缩计费。

mod compaction;
mod instructions;
mod prompt;

use std::collections::BTreeSet;
use std::sync::Arc;

use oc_protocol::{Compaction, MessageNode, SessionGoal, TodoItem};
use tokio::sync::watch;

use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::CompactionSignal;
use crate::harness::context::{
    ContextBudgetInput, ContextProjection, EnvironmentContext, ProjectInstructions,
    prune_tool_results,
};
use crate::harness::error::HarnessError;
use crate::harness::goal::is_goal_tool;
use crate::harness::hooks::{
    ContextPayload, EnvironmentPayload, HookEvent, HookPayload, PromptPayload,
};
use crate::harness::memory::MemorySnippet;
use crate::harness::provider::{ProviderError, ToolDefinition};
use crate::harness::skills::SkillMetadata;
use crate::harness::tools::{StepToolCatalog, ToolExposurePolicy, select_visible_tools};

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
        let mut compaction_applied = false;
        if let Some(reason) = trigger {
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
        let mut context = self.load_model_context(state).await?;
        self.emit_instructions_loaded(state, &context.instructions, "compact")
            .await?;
        let system_prompt = self.assemble_system_prompt(state, &context, &[]);
        let compacted = self
            .compact_context(state, &mut context, reason, cancel, &system_prompt)
            .await?;
        if !compacted {
            return Ok(None);
        }
        let projection = self.project_context(&context, &system_prompt);
        let estimated_tokens = projection.estimated_tokens;
        let packet = self.model_packet(&context, system_prompt, projection, estimated_tokens, true);
        state.step_tools = Some(Arc::clone(&packet.tool_catalog));
        Ok(Some(packet))
    }

    async fn load_model_context(
        &self,
        state: &LoopState<'_>,
    ) -> Result<ModelContext, HarnessError> {
        let messages = self.load_model_messages(state).await?;
        let active_head = messages.last().map(|message| message.id.clone());
        let compaction = match active_head.as_deref() {
            Some(head) => {
                self.compactions
                    .latest_for_head(&state.session.id, Some(head))
                    .await?
            }
            None => None,
        };
        let (tools, deferred_tool_count, tool_catalog) = self.load_visible_tools(state)?;
        let memory = self.recall_memory(state, &messages).await;
        let skill_index = self.recall_skills(state, &messages).await;
        let instructions = self.recall_instructions(state).await;
        let environment = self.snapshot_environment(state).await;
        let todos = self.todos.list(&state.session.id).await?;
        let goal = if state.settings.goal.enabled {
            self.goals.get(&state.session.id).await.map_err(|error| {
                tracing::warn!(session_id = %state.session.id, error = %error, "读取会话目标失败");
                HarnessError::Internal("读取会话目标失败".to_owned())
            })?
        } else {
            None
        };
        Ok(ModelContext {
            messages,
            compaction,
            tools,
            tool_catalog,
            deferred_tool_count,
            memory,
            skills: skill_index.skills,
            omitted_skills: skill_index.omitted,
            instructions,
            environment,
            todos,
            goal,
        })
    }

    /// 按模式/画像白名单与延迟策略筛选当前模型可见工具。
    fn load_visible_tools(
        &self,
        state: &LoopState<'_>,
    ) -> Result<(Vec<ToolDefinition>, usize, Arc<StepToolCatalog>), HarnessError> {
        let allowed = state
            .effective_allowed_tools()
            .map(|names| names.into_iter().collect::<BTreeSet<_>>());
        let top_level =
            state.session.parent_session_id.is_none() && state.session.delegation_depth == 0;
        let question_enabled = state.settings.question.enabled;
        let goal_enabled = top_level && state.settings.goal.enabled;
        let snapshot = StepToolCatalog::capture(self.tools.as_ref()).filter(|entry| {
            allowed
                .as_ref()
                .is_none_or(|names| names.contains(&entry.definition.name))
                && (question_enabled
                    || entry.definition.name != oc_protocol::tools::ASK_USER_QUESTION)
                && (goal_enabled || !is_goal_tool(&entry.definition.name))
        });
        let entries = snapshot.entries().to_vec();
        let policy = ToolExposurePolicy::from_settings(&state.settings.tool_search)
            .map_err(|error| HarnessError::ToolSetup(error.to_string()))?;
        let (tools, deferred) =
            select_visible_tools(entries, &policy, state.tool_activation.as_ref());
        Ok((tools, deferred, Arc::new(snapshot)))
    }

    pub(super) async fn load_model_messages(
        &self,
        state: &LoopState<'_>,
    ) -> Result<Vec<MessageNode>, HarnessError> {
        let mut messages = self.messages.list_messages(&state.session.id).await?;
        prune_tool_results(
            &mut messages,
            state.settings.tool_result_keep_recent,
            state.settings.tool_result_prune_chars,
        );
        Ok(messages)
    }
}
