//! 模型步上下文编排：加载、阈值触发、溢出恢复与压缩计费。
//!
//! 本模块只编排已有端口：Token 估算与投影由 `ContextAssembler` 完成，
//! 切点与摘要由 `CompactionEngine` 完成；压缩产生的摘要调用必须计入
//! 持久化账单与当前 run 预算，并受剩余墙钟时间约束。

use std::sync::Arc;
use std::time::Instant;

use oc_protocol::{Compaction, MessageNode};
use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::budget::{BudgetExceeded, BudgetKind};
use crate::harness::compaction::{
    CompactionError, CompactionReason, CompactionRequest, CompactionSignal,
};
use crate::harness::context::{ContextBudgetInput, ContextProjection, ContextRequest};
use crate::harness::error::HarnessError;
use crate::harness::memory::{
    MemoryQuery, MemorySnippet, query_terms, recall_scopes, to_snippets, within_token_budget,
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

impl StateMachineAgentLoop {
    /// 准备模型上下文；达到阈值时按触发策略压缩一次。
    pub(super) async fn prepare_model_context(
        &self,
        state: &LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Result<(ContextProjection, Vec<ToolDefinition>), HarnessError> {
        let mut context = self.load_model_context(state).await?;
        let projection = self.context.assemble(&ContextRequest {
            system_prompt: &state.system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
        });
        let fallback_tokens = self.estimate_model_context(&context, &state.system_prompt);
        let estimated_tokens = self
            .exact_or_estimated_tokens(
                state,
                &projection,
                &context.tools,
                fallback_tokens,
                cancel.clone(),
            )
            .await?;
        let model = self.settings.default_model.clone();
        let budget = self.budget_planner.plan(ContextBudgetInput {
            capabilities: &self.provider.capabilities(&model),
            configured_context_window_tokens: self.settings.context_window_tokens,
            configured_reserve_tokens: self.settings.reserve_tokens,
            estimated_tokens,
        });
        let signal = CompactionSignal::BeforeModelRequest {
            estimated_tokens,
            input_limit_tokens: budget.input_limit_tokens,
        };
        if let Some(reason) = self.compaction_trigger.evaluate(signal) {
            self.compact_context(state, &mut context, reason, cancel, AUTO_COMPACTION_METRIC)
                .await?;
        }
        Ok(self.project_model_context(&context, &state.system_prompt))
    }

    async fn exact_or_estimated_tokens(
        &self,
        state: &LoopState<'_>,
        projection: &ContextProjection,
        tools: &[ToolDefinition],
        fallback_tokens: u64,
        cancel: watch::Receiver<bool>,
    ) -> Result<u64, HarnessError> {
        if !self.settings.exact_token_counting {
            return Ok(fallback_tokens);
        }
        let request = self.chat_request(projection.clone(), tools.to_vec(), &state.system_prompt);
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
                Ok(fallback_tokens)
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
    ) -> Result<Option<(ContextProjection, Vec<ToolDefinition>)>, HarnessError> {
        let Some(reason) = self
            .compaction_trigger
            .evaluate(CompactionSignal::ProviderOverflow)
        else {
            return Ok(None);
        };
        let mut context = self.load_model_context(state).await?;
        let compacted = self
            .compact_context(
                state,
                &mut context,
                reason,
                cancel,
                OVERFLOW_COMPACTION_METRIC,
            )
            .await?;
        if !compacted {
            return Ok(None);
        }
        Ok(Some(
            self.project_model_context(&context, &state.system_prompt),
        ))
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

    fn estimate_model_context(&self, context: &ModelContext, system_prompt: &str) -> u64 {
        self.context.estimate(&ContextRequest {
            system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
        })
    }

    fn project_model_context(
        &self,
        context: &ModelContext,
        system_prompt: &str,
    ) -> (ContextProjection, Vec<ToolDefinition>) {
        let projection = self.context.assemble(&ContextRequest {
            system_prompt,
            messages: &context.messages,
            compaction: context.compaction.as_ref(),
            tools: &context.tools,
            memory: &context.memory,
            skills: &context.skills,
        });
        (projection, context.tools.clone())
    }

    /// 按最后一条用户消息召回长期记忆；失败只降级为空，不影响 turn。
    async fn recall_memory(
        &self,
        state: &LoopState<'_>,
        messages: &[MessageNode],
    ) -> Vec<MemorySnippet> {
        let settings = self.settings.memory;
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
        let ranked = self.memory_ranker.rank(candidates, &terms, now_ms);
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
        let settings = self.settings.skills;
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
        metric: &'static str,
    ) -> Result<bool, HarnessError> {
        self.budget
            .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
        self.check_model_usage_budgets(state.meta.run_id)?;
        let remaining = self.remaining_wall_time(state.meta.run_id)?;
        let model = self.settings.default_model.clone();
        let policy = self.compaction_policy(context.tools.clone(), &state.system_prompt);
        let request = CompactionRequest {
            session_id: state.session.id.clone(),
            reason,
            instructions: None,
            policy,
        };
        let started = Instant::now();
        let outcome =
            match tokio::time::timeout(remaining, self.compaction.compact(request, cancel)).await {
                Ok(Ok(Some(outcome))) => outcome,
                Ok(Ok(None)) => return Ok(false),
                Ok(Err(CompactionError::Cancelled)) => return Err(HarnessError::Cancelled),
                Ok(Err(error)) => return Err(HarnessError::Compaction(error)),
                Err(_) => {
                    let budget = self.budget.snapshot(state.meta.run_id, self.clock.now_ms());
                    return Err(BudgetExceeded::new(
                        BudgetKind::WallTimeMs,
                        budget.usage.elapsed_ms,
                        budget.limits.max_wall_time_ms,
                    )
                    .into());
                }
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
        self.telemetry
            .counter(metric, 1, &[(COMPACTION_TRIGGER_ATTR, reason.as_str())]);
        Ok(true)
    }
}
