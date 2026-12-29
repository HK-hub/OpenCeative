//! Driver 组合根：从仓储集合/Harness 或显式端口装配全部依赖。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::{Repositories, UnitOfWorkFactory};
use crate::harness::Harness;
use crate::harness::approval::ApprovalGateway;
use crate::harness::budget::{BudgetManager, InMemoryBudgetManager};
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, CompactionTrigger, DefaultCompactionEngine, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, ThresholdCompactionTrigger,
};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, DefaultContextAssembler, DefaultContextBudgetPlanner,
    DefaultPromptCacheStrategy, PromptCacheStrategy, TiktokenTokenEstimator, TokenEstimator,
};
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::{PolicyEvaluator, PolicyPipeline};
use crate::harness::provider::{ChatProvider, CostRecorder, build_persistent_cost_recorder};
use crate::harness::recovery::{DefaultFailureClassifier, DefaultRecoveryPolicy};
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::{InMemoryTelemetry, TelemetrySink};
use crate::harness::tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutor, ToolExecutorDeps,
};
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::ToolRegistry;

use super::state_machine::StateMachineAgentLoop;

/// 构造 [`StateMachineAgentLoop`] 的显式依赖集合。
///
/// 把仓储、Provider、工具、策略、审批、设置与共享 Hook 注册表集中注入，
/// 避免组合根绕过端口或每个循环各自创建 Hook 注册表。
pub struct AgentLoopDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 运行期设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 共享 Hook 注册表（与 ToolExecutor 及所有注入 turn 使用同一实例）。
    pub hooks: Arc<HookRegistry>,
}

struct ExecutorParts<'a> {
    repositories: &'a Repositories,
    tools: Arc<dyn ToolRegistry>,
    policy: Arc<dyn PolicyEvaluator>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<dyn SettingsProvider>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    telemetry: Arc<dyn TelemetrySink>,
    hooks: Arc<HookRegistry>,
}

struct DriverRuntime {
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    telemetry: Arc<dyn TelemetrySink>,
    context: Arc<dyn ContextAssembler>,
    estimator: Arc<dyn TokenEstimator>,
    budget_planner: Arc<dyn ContextBudgetPlanner>,
    prompt_cache: Arc<dyn PromptCacheStrategy>,
    compaction: Arc<dyn CompactionEngine>,
    compaction_trigger: Arc<dyn CompactionTrigger>,
    cost_recorder: Arc<CostRecorder>,
    budget: Arc<dyn BudgetManager>,
}

impl DriverRuntime {
    fn build(provider: &Arc<dyn ChatProvider>, repositories: &Repositories) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
        let estimator: Arc<dyn TokenEstimator> = Arc::new(TiktokenTokenEstimator::new());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let budget_planner: Arc<dyn ContextBudgetPlanner> = Arc::new(DefaultContextBudgetPlanner);
        let prompt_cache: Arc<dyn PromptCacheStrategy> = Arc::new(DefaultPromptCacheStrategy);
        let compaction: Arc<dyn CompactionEngine> = Arc::new(DefaultCompactionEngine::new(
            repositories.messages.clone(),
            repositories.compactions.clone(),
            Arc::clone(&estimator),
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(ProviderSummaryGenerator::new(Arc::clone(provider))),
            Arc::clone(&clock),
        ));
        let compaction_trigger: Arc<dyn CompactionTrigger> = Arc::new(ThresholdCompactionTrigger);
        let cost_recorder = build_persistent_cost_recorder(
            Arc::clone(&telemetry),
            repositories.model_calls.clone(),
        );
        let budget: Arc<dyn BudgetManager> = Arc::new(InMemoryBudgetManager::default());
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
            budget,
        }
    }
}

impl StateMachineAgentLoop {
    /// 使用显式依赖集合构造 Loop（测试、嵌入调用与注入 turn）。
    pub fn new(deps: AgentLoopDeps) -> Self {
        let AgentLoopDeps {
            repositories,
            provider,
            tools,
            policy,
            approvals,
            settings,
            hooks,
        } = deps;
        let runtime = DriverRuntime::build(&provider, &repositories);
        let policy: Arc<dyn PolicyEvaluator> = Arc::new(PolicyPipeline::builtin(policy));
        let executor = assemble_executor(ExecutorParts {
            repositories: &repositories,
            tools: Arc::clone(&tools),
            policy,
            approvals,
            settings: Arc::clone(&settings),
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            telemetry: Arc::clone(&runtime.telemetry),
            hooks: Arc::clone(&hooks),
        });
        Self {
            sessions: repositories.sessions.clone(),
            unit_of_work: repositories.unit_of_work.clone() as Arc<dyn UnitOfWorkFactory>,
            messages: repositories.messages.clone(),
            events: repositories.events.clone(),
            compactions: repositories.compactions.clone(),
            run_snapshots: repositories.run_snapshots.clone(),
            provider,
            context: runtime.context,
            estimator: runtime.estimator,
            memory_store: repositories.memories.clone(),
            memory_retriever: repositories.memory_retriever.clone(),
            skills: Arc::new(crate::harness::skills::FileSkillCatalog::user_default()),
            budget_planner: runtime.budget_planner,
            prompt_cache: runtime.prompt_cache,
            compaction: runtime.compaction,
            compaction_trigger: runtime.compaction_trigger,
            tools,
            executor,
            settings,
            clock: runtime.clock,
            ids: runtime.ids,
            telemetry: runtime.telemetry,
            cost_recorder: runtime.cost_recorder,
            budget: runtime.budget,
            hooks,
            failure_classifier: Arc::new(DefaultFailureClassifier),
            recovery_policy: Arc::new(DefaultRecoveryPolicy),
        }
    }

    /// 从已装配的 [`Harness`] 克隆全部端口构造 Loop。
    pub fn from_harness(harness: &Harness) -> Self {
        Self {
            sessions: harness.repositories.sessions.clone(),
            unit_of_work: harness.repositories.unit_of_work.clone() as Arc<dyn UnitOfWorkFactory>,
            messages: harness.repositories.messages.clone(),
            events: harness.repositories.events.clone(),
            compactions: harness.repositories.compactions.clone(),
            run_snapshots: harness.repositories.run_snapshots.clone(),
            provider: Arc::clone(&harness.provider),
            context: Arc::clone(&harness.context),
            estimator: Arc::clone(&harness.estimator),
            memory_store: harness.repositories.memories.clone(),
            memory_retriever: harness.repositories.memory_retriever.clone(),
            skills: Arc::new(crate::harness::skills::FileSkillCatalog::user_default()),
            budget_planner: Arc::clone(&harness.budget_planner),
            prompt_cache: Arc::clone(&harness.prompt_cache),
            compaction: Arc::clone(&harness.compaction),
            compaction_trigger: Arc::clone(&harness.compaction_trigger),
            tools: Arc::clone(&harness.tools),
            executor: Arc::clone(&harness.executor),
            settings: Arc::clone(&harness.settings) as Arc<dyn SettingsProvider>,
            clock: Arc::clone(&harness.clock),
            ids: Arc::clone(&harness.ids),
            telemetry: Arc::clone(&harness.telemetry),
            cost_recorder: Arc::clone(&harness.cost_recorder),
            budget: Arc::clone(&harness.budget),
            hooks: Arc::clone(&harness.hooks),
            failure_classifier: Arc::new(DefaultFailureClassifier),
            recovery_policy: Arc::new(DefaultRecoveryPolicy),
        }
    }
}

fn assemble_executor(parts: ExecutorParts<'_>) -> Arc<dyn ToolExecutor> {
    let config_resolver: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
        parts.repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    let environment_resolver = Arc::new(ExecutionEnvironmentResolver::new(
        Arc::new(ExecutionEnvironmentRegistry::builtin()),
        config_resolver,
    ));
    let result_policy = Arc::new(DefaultToolResultPolicy::live(
        Arc::clone(&parts.settings),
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
        telemetry: Arc::clone(&parts.telemetry),
        shell_resolver: Arc::new(crate::harness::terminal::SystemShellResolver::default()),
        hooks: parts.hooks,
    }));
    executor
}
