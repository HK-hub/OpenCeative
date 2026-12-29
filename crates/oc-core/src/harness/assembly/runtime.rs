//! 运行时默认适配器集合：时钟、标识、遥测、上下文、压缩与成本记账器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, CompactionTrigger, DefaultCompactionEngine, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, build_compaction_trigger,
};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, DefaultContextAssembler, DefaultContextBudgetPlanner,
    PromptCacheStrategy, TiktokenTokenEstimator, TokenEstimator, build_prompt_cache_strategy,
};
use crate::harness::provider::{ChatProvider, CostRecorder, build_persistent_cost_recorder};
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{InMemoryTelemetry, TelemetrySink};

/// 未显式注入时的运行时默认端口集合。
pub(super) struct RuntimeDefaults {
    pub(super) clock: Arc<dyn Clock>,
    pub(super) ids: Arc<dyn IdGenerator>,
    pub(super) telemetry: Arc<dyn TelemetrySink>,
    pub(super) context: Arc<dyn ContextAssembler>,
    pub(super) estimator: Arc<dyn TokenEstimator>,
    pub(super) budget_planner: Arc<dyn ContextBudgetPlanner>,
    pub(super) prompt_cache: Arc<dyn PromptCacheStrategy>,
    pub(super) compaction: Arc<dyn CompactionEngine>,
    pub(super) compaction_trigger: Arc<dyn CompactionTrigger>,
    pub(super) cost_recorder: Arc<CostRecorder>,
}

impl RuntimeDefaults {
    /// 按设置与仓储构造默认端口；所有端口均可由 `Harness` 字段在测试中替换。
    pub(super) fn build(
        provider: &Arc<dyn ChatProvider>,
        repositories: &Repositories,
        settings: &HarnessSettings,
    ) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
        let estimator: Arc<dyn TokenEstimator> = Arc::new(TiktokenTokenEstimator::new());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let budget_planner: Arc<dyn ContextBudgetPlanner> = Arc::new(DefaultContextBudgetPlanner);
        let prompt_cache = build_prompt_cache_strategy(settings);
        let compaction: Arc<dyn CompactionEngine> = Arc::new(DefaultCompactionEngine::new(
            repositories.messages.clone(),
            repositories.compactions.clone(),
            Arc::clone(&estimator),
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(ProviderSummaryGenerator::new(Arc::clone(provider))),
            Arc::clone(&clock),
        ));
        let compaction_trigger = build_compaction_trigger(settings);
        let cost_recorder = build_persistent_cost_recorder(
            Arc::clone(&telemetry),
            repositories.model_calls.clone(),
        );
        Self {
            clock,
            ids,
            telemetry,
            context,
            estimator,
            budget_planner,
            prompt_cache,
            compaction,
            compaction_trigger,
            cost_recorder,
        }
    }
}
