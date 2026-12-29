//! 默认上下文组装器：按优先级组合片段提供者并估算 Token。

use std::sync::Arc;

use super::index::compaction_start_index;
use super::ports::{ContextAssembler, ContextFragmentProvider, TokenEstimator};
use super::types::{ContextProjection, ContextRequest};
use crate::harness::context::fragments::{
    CompactionSummaryFragment, ConversationFragment, EnvironmentFragment,
    ProjectInstructionsFragment, SystemPromptFragment, TodoFragment,
};
use crate::harness::memory::{MemoryFragment, render_memory};
use crate::harness::skills::{SkillIndexFragment, render_skill_index};
use crate::harness::todo::render_todo_list;

const SUMMARY_OVERHEAD_TOKENS: u64 = 8;

/// 默认上下文组装器：按优先级组合已注册片段提供者。
pub struct DefaultContextAssembler {
    providers: Vec<Arc<dyn ContextFragmentProvider>>,
    estimator: Arc<dyn TokenEstimator>,
}

impl DefaultContextAssembler {
    /// 使用默认片段提供者创建组装器。
    pub fn builtin(estimator: Arc<dyn TokenEstimator>) -> Self {
        Self {
            providers: vec![
                Arc::new(SystemPromptFragment),
                Arc::new(ProjectInstructionsFragment),
                Arc::new(EnvironmentFragment),
                Arc::new(SkillIndexFragment),
                Arc::new(CompactionSummaryFragment),
                Arc::new(MemoryFragment),
                Arc::new(TodoFragment),
                Arc::new(ConversationFragment),
            ],
            estimator,
        }
    }

    /// 使用自定义片段集合创建组装器。
    pub fn new(
        mut providers: Vec<Arc<dyn ContextFragmentProvider>>,
        estimator: Arc<dyn TokenEstimator>,
    ) -> Self {
        providers.sort_by_key(|provider| provider.priority());
        Self {
            providers,
            estimator,
        }
    }

    /// 追加一个片段提供者并保持优先级排序。
    pub fn with_provider(mut self, provider: Arc<dyn ContextFragmentProvider>) -> Self {
        self.providers.push(provider);
        self.providers.sort_by_key(|provider| provider.priority());
        self
    }

    /// 返回注入的 token 估算器。
    pub fn estimator(&self) -> Arc<dyn TokenEstimator> {
        Arc::clone(&self.estimator)
    }
}

impl ContextAssembler for DefaultContextAssembler {
    fn assemble(&self, request: &ContextRequest<'_>) -> ContextProjection {
        let messages = self
            .providers
            .iter()
            .flat_map(|provider| provider.provide(request))
            .collect();
        let estimated_tokens = self.estimate(request);
        ContextProjection {
            messages,
            estimated_tokens,
        }
    }

    fn estimate(&self, request: &ContextRequest<'_>) -> u64 {
        let mut tokens = self.estimator.estimate_text(request.system_prompt);
        if let Some(compaction) = request.compaction {
            tokens = tokens
                .saturating_add(self.estimator.estimate_text(&compaction.summary))
                .saturating_add(SUMMARY_OVERHEAD_TOKENS);
        }
        if !request.memory.is_empty() {
            tokens =
                tokens.saturating_add(self.estimator.estimate_text(&render_memory(request.memory)));
        }
        if !request.skills.is_empty() {
            tokens = tokens.saturating_add(
                self.estimator
                    .estimate_text(&render_skill_index(request.skills)),
            );
        }
        if let Some(instructions) = request.project_instructions {
            let text = instructions.render();
            if !text.is_empty() {
                tokens = tokens.saturating_add(self.estimator.estimate_text(&text));
            }
        }
        if let Some(environment) = request.environment {
            tokens = tokens.saturating_add(self.estimator.estimate_text(&environment.render()));
        }
        if !request.todos.is_empty() {
            tokens = tokens.saturating_add(
                self.estimator
                    .estimate_text(&render_todo_list(request.todos)),
            );
        }
        let start = compaction_start_index(request.messages, request.compaction);
        for message in &request.messages[start..] {
            tokens = tokens.saturating_add(self.estimator.estimate_message(message));
        }
        tokens.saturating_add(self.estimator.estimate_tools(request.tools))
    }
}
