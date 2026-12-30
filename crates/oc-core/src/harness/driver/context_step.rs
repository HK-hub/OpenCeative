//! 模型步上下文编排：每步 Turn Packet 装配、阈值压缩、溢出恢复与压缩计费。
//!
//! 每个模型步重新装配模型可见快照：基础系统提示词 + Hook 注入上下文、
//! 记忆/技能片段、压缩摘要、对话消息（含后台/定时/团队注入通知）与动态工具池；
//! 同一份快照用于 token 估算、压缩策略、精确计数与最终 Provider 请求。

use std::time::{Duration, Instant};

use oc_protocol::{Compaction, MessageNode, TodoItem};
use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::{
    CompactionError, CompactionOutcome, CompactionReason, CompactionRequest, CompactionSignal,
};
use crate::harness::context::{
    ContextBudgetInput, ContextProjection, ContextRequest, EnvironmentContext, ProjectInstructions,
    prune_tool_results,
};
use crate::harness::error::HarnessError;
use crate::harness::hooks::{HookContext, HookDecision, HookScope};
use crate::harness::memory::MemorySnippet;
use crate::harness::prompts::{PromptAssemblyInput, apply_environment};
use crate::harness::provider::{ProviderError, ToolDefinition};
use crate::harness::skills::SkillMetadata;

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::support::{elapsed_ms, usage_update};

const AUTO_COMPACTION_METRIC: &str = "compaction.auto";
const OVERFLOW_COMPACTION_METRIC: &str = "compaction.overflow";
const COMPACTION_TRIGGER_ATTR: &str = "trigger";
const TOKEN_COUNT_EXACT_METRIC: &str = "token.count.exact";
const TOKEN_COUNT_FALLBACK_METRIC: &str = "token.count.fallback";

struct ModelContext {
    messages: Vec<MessageNode>,
    compaction: Option<Compaction>,
    tools: Vec<ToolDefinition>,
    memory: Vec<MemorySnippet>,
    skills: Vec<SkillMetadata>,
    instructions: ProjectInstructions,
    environment: EnvironmentContext,
    todos: Vec<TodoItem>,
}

/// 单个模型步的 Turn Packet：系统提示词、上下文投影与动态工具池。
pub(super) struct ModelTurnPacket {
    pub(super) projection: ContextProjection,
    pub(super) tools: Vec<ToolDefinition>,
    pub(super) system_prompt: String,
}

impl StateMachineAgentLoop {
    /// 准备模型上下文；每个模型步重新渲染系统提示词并按触发策略压缩一次。
    pub(super) async fn prepare_model_context(
        &self,
        state: &LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Result<ModelTurnPacket, HarnessError> {
        let mut context = self.load_model_context(state).await?;
        let system_prompt = self.assemble_system_prompt(state, &context);
        let projection = self.context.assemble(&ContextRequest {
            system_prompt: &system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
            project_instructions: Some(&context.instructions),
            environment: Some(&context.environment),
            todos: &context.todos,
        });
        let estimated_tokens = self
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
        if let Some(reason) = trigger {
            self.compact_context(state, &mut context, reason, cancel, &system_prompt)
                .await?;
        }
        Ok(self.project_model_context(&context, &system_prompt))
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
        state: &LoopState<'_>,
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
        let system_prompt = self.assemble_system_prompt(state, &context);
        let compacted = self
            .compact_context(state, &mut context, reason, cancel, &system_prompt)
            .await?;
        if !compacted {
            return Ok(None);
        }
        Ok(Some(self.project_model_context(&context, &system_prompt)))
    }

    async fn load_model_context(
        &self,
        state: &LoopState<'_>,
    ) -> Result<ModelContext, HarnessError> {
        let messages = self.load_model_messages(state).await?;
        let compaction = self
            .compactions
            .latest_compaction(&state.session.id)
            .await?;
        let mut tools = self.tools.definitions();
        if let Some(allowed) = state.effective_allowed_tools() {
            tools.retain(|definition| allowed.contains(&definition.name));
        }
        if !state.settings.question.enabled {
            tools.retain(|definition| definition.name != oc_protocol::tools::ASK_USER_QUESTION);
        }
        let memory = self.recall_memory(state, &messages).await;
        let skills = self.recall_skills(state, &messages).await;
        let instructions = self.recall_instructions(state).await;
        let environment = self.snapshot_environment(state).await;
        let todos = self.todos.list(&state.session.id).await?;
        Ok(ModelContext {
            messages,
            compaction,
            tools,
            memory,
            skills,
            instructions,
            environment,
            todos,
        })
    }

    async fn load_model_messages(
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

    /// 按会话模式装配本模型步系统提示词；显式覆盖（子代理/Agent 定义）优先。
    fn assemble_system_prompt(&self, state: &LoopState<'_>, context: &ModelContext) -> String {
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
                    platform: String::new(),
                    shell: String::new(),
                    date: String::new(),
                    git_branch: None,
                    git_dirty: None,
                    tools: context.tools.clone(),
                    skills: context.skills.clone(),
                    project_instructions: Some(context.instructions.clone()),
                };
                apply_environment(&mut input, &context.environment);
                self.prompt_assembler.assemble(&input).system_prompt
            }
        };
        state.system_prompt(&base)
    }

    fn project_model_context(
        &self,
        context: &ModelContext,
        system_prompt: &str,
    ) -> ModelTurnPacket {
        let projection = self.context.assemble(&ContextRequest {
            system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
            project_instructions: Some(&context.instructions),
            environment: Some(&context.environment),
            todos: &context.todos,
        });
        ModelTurnPacket {
            projection,
            tools: context.tools.clone(),
            system_prompt: system_prompt.to_owned(),
        }
    }

    async fn compact_context(
        &self,
        state: &LoopState<'_>,
        context: &mut ModelContext,
        reason: CompactionReason,
        cancel: watch::Receiver<bool>,
        system_prompt: &str,
    ) -> Result<bool, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let model = state
            .settings
            .compaction_model
            .clone()
            .unwrap_or_else(|| state.effective_model().to_owned());
        let policy = self.compaction_policy(
            &state.settings,
            &model,
            context.tools.clone(),
            system_prompt,
        );
        let hook_scope = HookScope::with_cwd(
            &state.session.id,
            state.meta.run_id,
            state.meta.turn_id,
            &state.cwd,
        );
        let instructions = match self
            .hooks
            .evaluate_async(&HookContext::compact_pre(
                hook_scope.clone(),
                reason.as_str(),
            ))
            .await
        {
            HookDecision::Block { reason } => {
                tracing::warn!(reason = %reason, "PreCompact Hook 阻断压缩");
                return Ok(false);
            }
            HookDecision::Inject { context } => Some(context),
            HookDecision::Continue => None,
        };
        let request = CompactionRequest {
            session_id: state.session.id.clone(),
            reason,
            instructions,
            policy,
        };
        let started = Instant::now();
        let Some(outcome) = self
            .run_compaction(state, request, remaining, cancel)
            .await?
        else {
            return Ok(false);
        };
        let estimate = self
            .record_model_cost(
                state,
                ModelCallKind::Compaction,
                &model,
                outcome.summary_usage,
                elapsed_ms(started),
            )
            .await?;
        self.budget.record_model_usage(
            state.meta.run_id,
            usage_update(outcome.summary_usage, estimate.total_cost_micros),
        )?;
        context.compaction = self
            .compactions
            .latest_compaction(&state.session.id)
            .await?;
        context.messages = self.load_model_messages(state).await?;
        self.telemetry.counter(
            compaction_metric(reason),
            1,
            &[(COMPACTION_TRIGGER_ATTR, reason.as_str())],
        );
        let _ = self
            .hooks
            .evaluate_async(&HookContext::compact_post(
                hook_scope,
                reason.as_str(),
                outcome.compaction.summary.clone(),
            ))
            .await;
        Ok(true)
    }

    async fn run_compaction(
        &self,
        state: &LoopState<'_>,
        request: CompactionRequest,
        remaining: Duration,
        cancel: watch::Receiver<bool>,
    ) -> Result<Option<CompactionOutcome>, HarnessError> {
        match tokio::time::timeout(remaining, self.compaction.compact(request, cancel)).await {
            Ok(Ok(outcome)) => Ok(outcome),
            Ok(Err(CompactionError::Cancelled)) => Err(HarnessError::Cancelled),
            Ok(Err(error)) => Err(HarnessError::Compaction(error)),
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
}

fn compaction_metric(reason: CompactionReason) -> &'static str {
    match reason {
        CompactionReason::OverflowRecovery => OVERFLOW_COMPACTION_METRIC,
        CompactionReason::AutoThreshold | CompactionReason::Manual => AUTO_COMPACTION_METRIC,
    }
}
