//! Harness 组合根：装配运行时端口、压缩/上下文/工具执行器与恢复注册表。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::Repositories;
use crate::harness::agent::AgentRegistry;
use crate::harness::approval::ApprovalGateway;
use crate::harness::background::InMemoryBackgroundTaskManager;
use crate::harness::budget::{BudgetManager, InMemoryBudgetManager};
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, CompactionTrigger, DefaultCompactionEngine, ProviderSummaryGenerator,
    RecentTokenCutPointSelector, build_compaction_trigger,
};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, DefaultContextAssembler, DefaultContextBudgetPlanner,
    PromptCacheStrategy, TiktokenTokenEstimator, TokenEstimator, build_prompt_cache_strategy,
};
use crate::harness::driver::TurnRegistry;
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::{
    PolicyEvaluator, PolicyPipeline, RulePolicyEvaluator, default_code_rules,
};
use crate::harness::provider::{ChatProvider, CostRecorder, build_persistent_cost_recorder};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};
use crate::harness::telemetry::{InMemoryTelemetry, TelemetrySink};
use crate::harness::tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutor, ToolExecutorDeps,
};
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::{BuiltinToolDeps, InMemoryToolRegistry, ToolRegistry};

/// Core 持有的 Harness 运行时依赖集合。
#[derive(Clone)]
pub struct Harness {
    /// 模型 Provider 端口。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表端口。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器端口。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 工具执行器端口。
    pub executor: Arc<dyn ToolExecutor>,
    /// 上下文组装器端口。
    pub context: Arc<dyn ContextAssembler>,
    /// Token 估算端口（上下文预算、记忆裁剪共用）。
    pub estimator: Arc<dyn TokenEstimator>,
    /// 上下文预算规划端口。
    pub budget_planner: Arc<dyn ContextBudgetPlanner>,
    /// Prompt Cache 前缀策略端口。
    pub prompt_cache: Arc<dyn PromptCacheStrategy>,
    /// 压缩引擎端口。
    pub compaction: Arc<dyn CompactionEngine>,
    /// 自动压缩触发策略端口。
    pub compaction_trigger: Arc<dyn CompactionTrigger>,
    /// Harness 设置。
    pub settings: Arc<HarnessSettings>,
    /// 每会话至多一个运行中 turn 的协调器与恢复器。
    pub turns: Arc<TurnRegistry>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器端口。
    pub ids: Arc<dyn IdGenerator>,
    /// 已装配的仓储集合。
    pub repositories: Repositories,
    /// 执行环境解析器（读取数据库配置）。
    pub environment_resolver: Arc<ExecutionEnvironmentResolver>,
    /// Provider 成本记账器（计算、账本累计与遥测）。
    pub cost_recorder: Arc<CostRecorder>,
    /// Agent run 预算管理器。
    pub budget: Arc<dyn BudgetManager>,
    /// Agent 定义注册表（ReAct 等）。
    pub agents: Arc<AgentRegistry>,
}

struct RuntimeDefaults {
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
}

impl RuntimeDefaults {
    fn build(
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

struct ExecutorAssembly<'a> {
    repositories: &'a Repositories,
    tools: Arc<dyn ToolRegistry>,
    policy: Arc<dyn PolicyEvaluator>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<HarnessSettings>,
    runtime: &'a RuntimeDefaults,
    environment_resolver: Arc<ExecutionEnvironmentResolver>,
}

impl Harness {
    /// 使用数据库仓储与默认适配器装配 Harness。
    pub fn new(
        repositories: &Repositories,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> Result<Self, HarnessSettingsError> {
        settings.validate()?;
        let settings = Arc::new(settings);
        let repositories = repositories.clone();
        let runtime = RuntimeDefaults::build(&provider, &repositories, settings.as_ref());
        let environment_resolver = build_environment_resolver(&repositories);
        // 技能开关关闭时不注册 load_skill，模型也就无法按需加载正文。
        let skills: Option<Arc<dyn crate::harness::skills::SkillCatalog>> =
            if settings.skills.enabled {
                Some(Arc::new(
                    crate::harness::skills::FileSkillCatalog::user_default(),
                ))
            } else {
                None
            };
        let tools: Arc<dyn ToolRegistry> = Arc::new(InMemoryToolRegistry::builtin_code_with_deps(
            BuiltinToolDeps {
                memory: Some(Arc::clone(&repositories.memories)),
                skills,
                tasks: Some(Arc::clone(&repositories.tasks)),
                background: Some(Arc::new(InMemoryBackgroundTaskManager::new(
                    settings.background,
                ))),
                ..BuiltinToolDeps::default()
            },
        ));
        let policy: Arc<dyn PolicyEvaluator> = Arc::new(PolicyPipeline::builtin(Arc::new(
            RulePolicyEvaluator::new(default_code_rules()),
        )));
        let executor = build_executor(ExecutorAssembly {
            repositories: &repositories,
            tools: Arc::clone(&tools),
            policy: Arc::clone(&policy),
            approvals,
            settings: Arc::clone(&settings),
            runtime: &runtime,
            environment_resolver: Arc::clone(&environment_resolver),
        });
        let turns = Arc::new(TurnRegistry::with_recovery(
            repositories.run_snapshots.clone(),
            repositories.events.clone(),
            Arc::clone(&runtime.clock),
        ));
        let budget: Arc<dyn BudgetManager> = Arc::new(InMemoryBudgetManager::default());
        let agents = Arc::new(AgentRegistry::builtin());
        Ok(Self {
            provider,
            tools,
            policy,
            executor,
            context: runtime.context,
            estimator: runtime.estimator,
            budget_planner: runtime.budget_planner,
            prompt_cache: runtime.prompt_cache,
            compaction: runtime.compaction,
            compaction_trigger: runtime.compaction_trigger,
            settings,
            turns,
            telemetry: runtime.telemetry,
            clock: runtime.clock,
            ids: runtime.ids,
            repositories,
            environment_resolver,
            cost_recorder: Arc::clone(&runtime.cost_recorder),
            budget,
            agents,
        })
    }
}

fn build_environment_resolver(repositories: &Repositories) -> Arc<ExecutionEnvironmentResolver> {
    let config_resolver: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    Arc::new(ExecutionEnvironmentResolver::new(
        Arc::new(ExecutionEnvironmentRegistry::builtin()),
        config_resolver,
    ))
}

fn build_executor(parts: ExecutorAssembly<'_>) -> Arc<dyn ToolExecutor> {
    let result_policy = Arc::new(DefaultToolResultPolicy::new(
        parts.settings.max_tool_output_chars,
        Some(parts.repositories.spills.clone()),
    ));
    Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
        tools: parts.tools,
        policy: parts.policy,
        approvals: parts.approvals,
        executions: parts.environment_resolver,
        validator: Arc::new(JsonSchemaValidator),
        result_policy,
        events: parts.repositories.events.clone(),
        approval_store: Some(parts.repositories.approvals.clone()),
        settings: parts.settings,
        clock: Arc::clone(&parts.runtime.clock),
        ids: Arc::clone(&parts.runtime.ids),
        telemetry: Arc::clone(&parts.runtime.telemetry),
        shell_resolver: Arc::new(crate::harness::terminal::SystemShellResolver::default()),
        hooks: Arc::new(HookRegistry::builtin(Arc::clone(&parts.runtime.telemetry))),
    }))
}
