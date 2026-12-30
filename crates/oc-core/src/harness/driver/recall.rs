//! 模型步上下文召回：记忆、技能索引、项目指令与环境快照。

use std::sync::Arc;

use oc_protocol::MessageNode;

use crate::harness::context::{EnvironmentContext, ProjectInstructions, ProjectInstructionsLoader};
use crate::harness::memory::{
    DefaultMemoryRanker, ExponentialMemoryDecay, MemoryQuery, MemoryRanker, MemorySnippet,
    query_terms, recall_scopes, to_snippets, within_token_budget,
};
use crate::harness::skills::{SkillIndexSelection, within_token_budget as skills_budget};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;

const MEMORY_RECALL_METRIC: &str = "memory.recall.hits";
const MEMORY_RECALL_FAILED_METRIC: &str = "memory.recall.failed";
const SKILLS_ACTIVE_METRIC: &str = "skills.active";

impl StateMachineAgentLoop {
    /// 按最后一条用户消息召回长期记忆；失败只降级为空，不影响 turn。
    pub(super) async fn recall_memory(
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
    pub(super) async fn recall_skills(
        &self,
        state: &LoopState<'_>,
        _messages: &[MessageNode],
    ) -> SkillIndexSelection {
        let settings = state.settings.skills;
        if !settings.enabled {
            return SkillIndexSelection::default();
        }
        let catalog = Arc::clone(&self.skills);
        let project_dir = std::path::PathBuf::from(&state.session.cwd);
        // 目录扫描是阻塞 IO，放到阻塞线程池执行，避免占用 Tokio 工作线程。
        let listed = tokio::task::spawn_blocking(move || catalog.list(&project_dir)).await;
        let skills = match listed {
            Ok(Ok(skills)) => skills,
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "技能目录扫描失败，本轮跳过技能索引");
                return SkillIndexSelection::default();
            }
            Err(error) => {
                tracing::warn!(error = %error, "技能目录扫描任务失败");
                return SkillIndexSelection::default();
            }
        };
        // disable-model-invocation 技能不由模型自动发现；仅保留可由模型加载的技能。
        let skills: Vec<_> = skills
            .into_iter()
            .filter(|skill| !skill.disable_model_invocation)
            .collect();
        let bounded = skills_budget(skills, settings.max_tokens, |text| {
            self.estimator.estimate_text(text)
        });
        if !bounded.skills.is_empty() {
            self.telemetry
                .counter(SKILLS_ACTIVE_METRIC, bounded.skills.len() as u64, &[]);
        }
        bounded
    }

    pub(super) async fn recall_instructions(&self, state: &LoopState<'_>) -> ProjectInstructions {
        let loader: Arc<dyn ProjectInstructionsLoader> = Arc::clone(&self.instructions_loader);
        let workspace = state.cwd.clone();
        let extra_dirs: Vec<std::path::PathBuf> = state.instruction_dirs.iter().cloned().collect();
        match tokio::task::spawn_blocking(move || loader.load_with_dirs(&workspace, &extra_dirs))
            .await
        {
            Ok(instructions) => instructions,
            Err(error) => {
                tracing::warn!(error = %error, "项目指令加载任务失败，本轮跳过");
                ProjectInstructions::default()
            }
        }
    }

    pub(super) async fn snapshot_environment(&self, state: &LoopState<'_>) -> EnvironmentContext {
        let provider = Arc::clone(&self.environment_provider);
        let workspace = state.cwd.clone();
        let settings = Arc::clone(&state.settings);
        match tokio::task::spawn_blocking(move || provider.snapshot(&workspace, &settings)).await {
            Ok(environment) => environment,
            Err(error) => {
                tracing::warn!(error = %error, "环境上下文采集任务失败，本轮降级");
                EnvironmentContext {
                    workspace: state.cwd.display().to_string(),
                    platform: crate::harness::prompts::PromptVariables::detect_platform()
                        .to_owned(),
                    shell: state.settings.command_shell.as_str().to_owned(),
                    date_utc: String::new(),
                    git_branch: None,
                    git_dirty: None,
                }
            }
        }
    }
}
