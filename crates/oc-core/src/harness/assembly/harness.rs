//! `Harness` 组合根：持有全部已装配端口，并接收外部注入的 Provider、设置与审批网关。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::agent::AgentRegistry;
use crate::harness::approval::ApprovalGateway;
use crate::harness::background::BackgroundTaskManager;
use crate::harness::budget::{BudgetManager, InMemoryBudgetManager};
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::compaction::{CompactionEngine, CompactionTrigger};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, PromptCacheStrategy, TokenEstimator,
};
use crate::harness::cron::CronScheduler;
use crate::harness::driver::TurnRegistry;
use crate::harness::execution::ExecutionEnvironmentResolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::{ChatProvider, CostRecorder};
use crate::harness::settings::{
    HarnessSettings, HarnessSettingsError, LiveSettings, SettingsProvider,
};
use crate::harness::team::TeamManager;
use crate::harness::telemetry::{OtelGuard, TelemetrySink, build_telemetry};
use crate::harness::tool_executor::ToolExecutor;
use crate::harness::tools::ToolRegistry;
use crate::harness::worktree::WorktreeManager;

use super::builders::{
    build_environment_resolver, build_executor, build_policy, build_turns, build_worktree_manager,
};
use super::parts::{ExecutorAssembly, HarnessAssembled, ToolAssembly};
use super::runtime::RuntimeDefaults;
use super::tools::assemble_tools;

/// Core 持有的 Harness 运行时依赖集合。
#[derive(Clone)]
pub struct Harness {
    /// 模型 Provider 端口。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表端口。
    pub tools: Arc<dyn ToolRegistry>,
    /// 定时任务调度端口。
    pub cron: Arc<dyn CronScheduler>,
    /// Agent Teams 管理端口。
    pub team: Arc<dyn TeamManager>,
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
    /// 可热替换的运行期设置存储。
    pub settings: Arc<LiveSettings>,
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
    /// 任务级 Git worktree 管理器端口。
    pub worktree: Arc<dyn WorktreeManager>,
    /// 后台任务管理端口。
    pub background: Arc<dyn BackgroundTaskManager>,
    /// 共享 Hook 注册表（普通 turn、注入 turn 与工具执行器共用）。
    pub hooks: Arc<HookRegistry>,
    /// OpenTelemetry 关闭句柄；未启用 OTel 导出时为 `None`。
    pub telemetry_guard: Option<OtelGuard>,
}

impl Harness {
    /// 使用数据库仓储与默认适配器装配 Harness。
    pub fn new(
        repositories: &Repositories,
        provider: Arc<dyn ChatProvider>,
        settings: HarnessSettings,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> Result<Self, HarnessSettingsError> {
        let settings = Arc::new(LiveSettings::new(settings)?);
        let provider_settings: Arc<dyn SettingsProvider> = settings.clone();
        let repositories = repositories.clone();
        let telemetry_setup = build_telemetry_setup(&settings)?;
        let runtime =
            RuntimeDefaults::build(&provider, &repositories, Arc::clone(&telemetry_setup.sink));
        let environment_resolver = build_environment_resolver(&repositories);
        let policy = build_policy();
        let turns = build_turns(&repositories, &runtime.clock);
        let worktree = build_worktree_manager(&repositories, &runtime.clock);
        let hooks = Arc::new(HookRegistry::builtin(Arc::clone(&runtime.telemetry)));
        let assembled = assemble_tools(ToolAssembly {
            repositories: &repositories,
            provider: &provider,
            settings: &provider_settings,
            policy: &policy,
            approvals: &approvals,
            turns: &turns,
            clock: &runtime.clock,
            worktree: &worktree,
            hooks: &hooks,
        });
        let executor = build_executor(ExecutorAssembly {
            repositories: &repositories,
            tools: Arc::clone(&assembled.tools),
            policy: Arc::clone(&policy),
            approvals,
            settings: Arc::clone(&provider_settings),
            runtime: &runtime,
            environment_resolver: Arc::clone(&environment_resolver),
            hooks: Arc::clone(&hooks),
        });
        Ok(Self::from_assembled(HarnessAssembled {
            provider,
            tools: assembled.tools,
            cron: assembled.cron,
            team: assembled.team,
            background: assembled.background,
            policy,
            executor,
            settings,
            turns,
            repositories,
            environment_resolver,
            runtime,
            worktree,
            hooks,
            telemetry_guard: telemetry_setup.guard,
        }))
    }

    fn from_assembled(parts: HarnessAssembled) -> Self {
        let runtime = parts.runtime;
        let budget: Arc<dyn BudgetManager> = Arc::new(InMemoryBudgetManager::default());
        let agents = Arc::new(AgentRegistry::builtin());
        Self {
            provider: parts.provider,
            tools: parts.tools,
            cron: parts.cron,
            team: parts.team,
            policy: parts.policy,
            executor: parts.executor,
            context: runtime.context,
            estimator: runtime.estimator,
            budget_planner: runtime.budget_planner,
            prompt_cache: runtime.prompt_cache,
            compaction: runtime.compaction,
            compaction_trigger: runtime.compaction_trigger,
            settings: parts.settings,
            turns: parts.turns,
            telemetry: runtime.telemetry,
            clock: runtime.clock,
            ids: runtime.ids,
            repositories: parts.repositories,
            environment_resolver: parts.environment_resolver,
            cost_recorder: runtime.cost_recorder,
            budget,
            agents,
            worktree: parts.worktree,
            background: parts.background,
            hooks: parts.hooks,
            telemetry_guard: parts.telemetry_guard,
        }
    }

    /// 返回当前生效设置快照；配置热加载成功后读取到新代际。
    pub fn current_settings(&self) -> Arc<HarnessSettings> {
        self.settings.snapshot()
    }
}

fn build_telemetry_setup(
    settings: &LiveSettings,
) -> Result<crate::harness::telemetry::TelemetrySetup, HarnessSettingsError> {
    build_telemetry(&settings.snapshot().telemetry)
        .map_err(|error| HarnessSettingsError::TelemetryInit(error.to_string()))
}
