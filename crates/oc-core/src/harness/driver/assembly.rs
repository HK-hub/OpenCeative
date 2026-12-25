//! Driver 组合根：从 Store/Harness 或显式端口装配全部依赖。

use std::sync::Arc;

use crate::Store;
use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::Repositories;
use crate::harness::Harness;
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, DefaultCompactionEngine, ProviderSummaryGenerator,
    RecentTokenCutPointSelector,
};
use crate::harness::context::{
    ApproxTokenEstimator, ContextAssembler, DefaultContextAssembler, TokenEstimator,
};
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::policy::{PolicyEvaluator, PolicyPipeline};
use crate::harness::provider::{ChatProvider, CostRecorder, build_default_cost_recorder};
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{InMemoryTelemetry, TelemetrySink};
use crate::harness::tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutor, ToolExecutorDeps,
};
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::ToolRegistry;

use super::state_machine::StateMachineAgentLoop;

struct ExecutorParts<'a> {
    store: &'a Store,
    repositories: &'a Repositories,
    tools: Arc<dyn ToolRegistry>,
    policy: Arc<dyn PolicyEvaluator>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<HarnessSettings>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    telemetry: Arc<dyn TelemetrySink>,
}

struct DriverRuntime {
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    telemetry: Arc<dyn TelemetrySink>,
    context: Arc<dyn ContextAssembler>,
    compaction: Arc<dyn CompactionEngine>,
    cost_recorder: Arc<CostRecorder>,
}

impl DriverRuntime {
    fn build(provider: &Arc<dyn ChatProvider>, repositories: &Repositories) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
        let estimator: Arc<dyn TokenEstimator> = Arc::new(ApproxTokenEstimator::default());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let compaction: Arc<dyn CompactionEngine> = Arc::new(DefaultCompactionEngine::new(
            repositories.messages.clone(),
            repositories.compactions.clone(),
            estimator,
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(ProviderSummaryGenerator::new(Arc::clone(provider))),
            Arc::clone(&clock),
        ));
        let cost_recorder = build_default_cost_recorder(Arc::clone(&telemetry));
        Self {
            clock,
            ids,
            telemetry,
            context,
            compaction,
            cost_recorder,
        }
    }
}

impl StateMachineAgentLoop {
    /// 使用 Store 与显式端口兼容构造 Driver（测试与旧调用路径）。
    pub fn new(
        store: Store,
        provider: Arc<dyn ChatProvider>,
        tools: Arc<dyn ToolRegistry>,
        policy: Arc<dyn PolicyEvaluator>,
        approvals: Arc<dyn ApprovalGateway>,
        settings: Arc<HarnessSettings>,
    ) -> Self {
        let repositories = store.repositories().clone();
        let runtime = DriverRuntime::build(&provider, &repositories);
        let policy: Arc<dyn PolicyEvaluator> = Arc::new(PolicyPipeline::builtin(policy));
        let executor = assemble_executor(ExecutorParts {
            store: &store,
            repositories: &repositories,
            tools: Arc::clone(&tools),
            policy,
            approvals,
            settings: Arc::clone(&settings),
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            telemetry: Arc::clone(&runtime.telemetry),
        });
        Self {
            sessions: repositories.sessions.clone(),
            messages: repositories.messages.clone(),
            events: repositories.events.clone(),
            compactions: repositories.compactions.clone(),
            run_snapshots: repositories.run_snapshots.clone(),
            provider,
            context: runtime.context,
            compaction: runtime.compaction,
            tools,
            executor,
            settings,
            clock: runtime.clock,
            ids: runtime.ids,
            telemetry: runtime.telemetry,
            cost_recorder: runtime.cost_recorder,
        }
    }

    /// 从已装配的 [`Harness`] 克隆全部端口构造 Loop。
    pub fn from_harness(harness: &Harness) -> Self {
        Self {
            sessions: harness.repositories.sessions.clone(),
            messages: harness.repositories.messages.clone(),
            events: harness.repositories.events.clone(),
            compactions: harness.repositories.compactions.clone(),
            run_snapshots: harness.repositories.run_snapshots.clone(),
            provider: Arc::clone(&harness.provider),
            context: Arc::clone(&harness.context),
            compaction: Arc::clone(&harness.compaction),
            tools: Arc::clone(&harness.tools),
            executor: Arc::clone(&harness.executor),
            settings: Arc::clone(&harness.settings),
            clock: Arc::clone(&harness.clock),
            ids: Arc::clone(&harness.ids),
            telemetry: Arc::clone(&harness.telemetry),
            cost_recorder: Arc::clone(&harness.cost_recorder),
        }
    }
}

fn assemble_executor(parts: ExecutorParts<'_>) -> Arc<dyn ToolExecutor> {
    let config_resolver: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
        Arc::new(parts.store.clone()),
        Arc::new(DefaultConfigValidator),
    ));
    let environment_resolver = Arc::new(ExecutionEnvironmentResolver::new(
        Arc::new(ExecutionEnvironmentRegistry::builtin()),
        config_resolver,
    ));
    let result_policy = Arc::new(DefaultToolResultPolicy::new(
        parts.settings.max_tool_output_chars,
        Some(parts.repositories.spills.clone()),
    ));
    let executor: Arc<dyn ToolExecutor> = Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
        tools: parts.tools,
        policy: parts.policy,
        approvals: parts.approvals,
        executions: Arc::clone(&environment_resolver),
        validator: Arc::new(JsonSchemaValidator),
        result_policy,
        events: parts.repositories.events.clone(),
        approval_store: Some(parts.repositories.approvals.clone()),
        settings: parts.settings,
        clock: parts.clock,
        ids: parts.ids,
        telemetry: parts.telemetry,
        shell_resolver: Arc::new(crate::harness::terminal::SystemShellResolver::default()),
    }));
    executor
}
