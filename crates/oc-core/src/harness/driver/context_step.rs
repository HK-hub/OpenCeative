//! 模型步上下文编排：每步 Turn Packet 装配、阈值压缩、溢出恢复与压缩计费。
//!
//! 每个模型步重新装配模型可见快照：基础系统提示词 + Hook 注入上下文、
//! 记忆/技能片段、压缩摘要、对话消息（含后台/定时/团队注入通知）与动态工具池；
//! 同一份快照用于 token 估算、压缩策略、精确计数与最终 Provider 请求。

use std::sync::Arc;
use std::time::{Duration, Instant};

use oc_protocol::{Compaction, MessageNode};
use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::{
    CompactionError, CompactionOutcome, CompactionReason, CompactionRequest, CompactionSignal,
};
use crate::harness::context::{ContextBudgetInput, ContextProjection, ContextRequest};
use crate::harness::error::HarnessError;
use crate::harness::memory::{
    DefaultMemoryRanker, ExponentialMemoryDecay, MemoryQuery, MemoryRanker, MemorySnippet,
    query_terms, recall_scopes, to_snippets, within_token_budget,
};
use crate::harness::provider::{ProviderError, ToolDefinition};
use crate::harness::skills::{SkillMetadata, within_token_budget as skills_budget};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::support::{elapsed_ms, usage_update};

const AUTO_COMPACTION_METRIC: &str = "compaction.auto";
const OVERFLOW_COMPACTION_METRIC: &str = "compaction.overflow";
const COMPACTION_TRIGGER_ATTR: &str = "trigger";
const TOKEN_COUNT_EXACT_METRIC: &str = "token.count.exact";
const TOKEN_COUNT_FALLBACK_METRIC: &str = "token.count.fallback";
const MEMORY_RECALL_METRIC: &str = "memory.recall.hits";
const MEMORY_RECALL_FAILED_METRIC: &str = "memory.recall.failed";
const SKILLS_ACTIVE_METRIC: &str = "skills.active";

struct ModelContext {
    messages: Vec<MessageNode>,
    compaction: Option<Compaction>,
    tools: Vec<ToolDefinition>,
    memory: Vec<MemorySnippet>,
    skills: Vec<SkillMetadata>,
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
        let system_prompt = state.system_prompt();
        let mut context = self.load_model_context(state).await?;
        let projection = self.context.assemble(&ContextRequest {
            system_prompt: &system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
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
        let model = state.settings.default_model.clone();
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
        let request = self.chat_request(
            &state.settings,
            projection.clone(),
            tools.to_vec(),
            system_prompt,
        );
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
        let system_prompt = state.system_prompt();
        let mut context = self.load_model_context(state).await?;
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
        let messages = self.messages.list_messages(&state.session.id).await?;
        let compaction = self
            .compactions
            .latest_compaction(&state.session.id)
            .await?;
        let tools = self.tools.definitions();
        let memory = self.recall_memory(state, &messages).await;
        let skills = self.recall_skills(state, &messages).await;
        Ok(ModelContext {
            messages,
            compaction,
            tools,
            memory,
            skills,
        })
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
        });
        ModelTurnPacket {
            projection,
            tools: context.tools.clone(),
            system_prompt: system_prompt.to_owned(),
        }
    }

    /// 按最后一条用户消息召回长期记忆；失败只降级为空，不影响 turn。
    async fn recall_memory(
        &self,
        state: &LoopState<'_>,
        messages: &[MessageNode],
    ) -> Vec<MemorySnippet> {
        let settings = state.settings.memory;
        if !settings.enabled {
            return Vec::new();
        }
        let Some(query) = messages
            .iter()
            .rev()
            .find(|message| message.role == oc_protocol::MessageRole::User)
            .map(|message| message.content.as_str())
        else {
            return Vec::new();
        };
        let terms = query_terms(query);
        let now_ms = self.clock.now_ms();
        let request = MemoryQuery {
            scopes: recall_scopes(&state.session.cwd, &state.session.id),
            terms: terms.clone(),
            limit: settings.recall_top_k,
            include_pinned: true,
            now_ms,
        };
        let candidates = match self.memory_retriever.retrieve(request).await {
            Ok(candidates) => candidates,
            Err(error) => {
                tracing::warn!(error = %error, "记忆召回失败，本轮跳过记忆注入");
                self.telemetry.counter(MEMORY_RECALL_FAILED_METRIC, 1, &[]);
                return Vec::new();
            }
        };
        let ranker = DefaultMemoryRanker::new(ExponentialMemoryDecay::new(
            state.settings.memory.decay_half_life_days,
        ));
        let ranked = ranker.rank(candidates, &terms, now_ms);
        let hits: Vec<_> = ranked.into_iter().take(settings.recall_top_k).collect();
        let snippets =
            within_token_budget(to_snippets(&hits), settings.recall_max_tokens, |text| {
                self.estimator.estimate_text(text)
            });
        if snippets.is_empty() {
            return Vec::new();
        }
        let ids: Vec<String> = snippets.iter().map(|snippet| snippet.id.clone()).collect();
        if let Err(error) = self.memory_store.record_recall(&ids, now_ms).await {
            tracing::warn!(error = %error, "记忆召回计数写入失败");
        }
        self.telemetry
            .counter(MEMORY_RECALL_METRIC, ids.len() as u64, &[]);
        snippets
    }

    /// 列出用户级 + 项目级技能索引；正文留给模型按需 `load_skill`（渐进式披露）。
    async fn recall_skills(
        &self,
        state: &LoopState<'_>,
        _messages: &[MessageNode],
    ) -> Vec<SkillMetadata> {
        let settings = state.settings.skills;
        if !settings.enabled {
            return Vec::new();
        }
        let catalog = Arc::clone(&self.skills);
        let project_dir = std::path::PathBuf::from(&state.session.cwd);
        // 目录扫描是阻塞 IO，放到阻塞线程池执行，避免占用 Tokio 工作线程。
        let listed = tokio::task::spawn_blocking(move || catalog.list(&project_dir)).await;
        let skills = match listed {
            Ok(Ok(skills)) => skills,
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "技能目录扫描失败，本轮跳过技能索引");
                return Vec::new();
            }
            Err(error) => {
                tracing::warn!(error = %error, "技能目录扫描任务失败");
                return Vec::new();
            }
        };
        let bounded = skills_budget(skills, settings.max_tokens, |text| {
            self.estimator.estimate_text(text)
        });
        if !bounded.is_empty() {
            self.telemetry
                .counter(SKILLS_ACTIVE_METRIC, bounded.len() as u64, &[]);
        }
        bounded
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
        let model = state.settings.default_model.clone();
        let policy = self.compaction_policy(&state.settings, context.tools.clone(), system_prompt);
        let request = CompactionRequest {
            session_id: state.session.id.clone(),
            reason,
            instructions: None,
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
        context.messages = self.messages.list_messages(&state.session.id).await?;
        self.telemetry.counter(
            compaction_metric(reason),
            1,
            &[(COMPACTION_TRIGGER_ATTR, reason.as_str())],
        );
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
