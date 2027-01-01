//! `Harness` 组合根：持有全部已装配端口，并接收外部注入的 Provider、设置与审批网关。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::domain::repositories::WakeSource;
use crate::harness::agent::AgentRegistry;
use crate::harness::approval::ApprovalGateway;
use crate::harness::background::BackgroundTaskManager;
use crate::harness::budget::BudgetManager;
use crate::harness::checkpoint::{
    CheckpointManager, CheckpointManagerDeps, DefaultCheckpointManager,
    GitShadowWorkspaceSnapshotBackend, default_app_data_dir,
};
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::compaction::{CompactionEngine, CompactionTrigger};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, FileProjectInstructionsLoader, PromptCacheStrategy,
    TokenEstimator,
};
use crate::harness::cron::CronScheduler;
use crate::harness::driver::TurnRegistry;
use crate::harness::driver::{
    AgentLoopFactory, AgentLoopFactoryDeps, LoopRuntime, LoopRuntimeDeps,
};
use crate::harness::event_trigger::{
    DefaultEventTriggerService, EventTriggerListener, EventTriggerService,
};
use crate::harness::execution::ExecutionEnvironmentResolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::mode::ModeRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::{ChatProvider, CostRecorder};
use crate::harness::question::QuestionBroker;
use crate::harness::session_runner::{DefaultSessionRunner, SessionRunner, SessionRunnerDeps};
use crate::harness::settings::{
    HarnessSettings, HarnessSettingsError, LiveSettings, SettingsProvider,
};
use crate::harness::skills::{FileSkillCatalog, SkillCatalog};
use crate::harness::team::TeamManager;
use crate::harness::telemetry::{OtelGuard, TelemetrySink, build_telemetry};
use crate::harness::terminal_session::{
    InProcessTerminalSessionSupervisor, TerminalSessionSupervisor,
};
use crate::harness::tool_executor::{ToolExecutor, ToolExecutorAssembly, assemble_tool_executor};
use crate::harness::tools::{InMemoryToolRegistry, ToolRegistry};
use crate::harness::workspace_search::{IgnoreWorkspaceFileSearcher, WorkspaceFileSearcher};
use crate::harness::worktree::WorktreeManager;

use super::builders::{
    build_environment_resolver, build_policy, build_turns, build_worktree_manager,
};
use super::parts::{HarnessAssembled, ToolAssembly};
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
    /// 审批网关端口（供恢复会话等注入 turn 使用）。
    pub approvals: Arc<dyn ApprovalGateway>,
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
    /// 会话检查点管理器。
    pub checkpoints: Arc<dyn CheckpointManager>,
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
    /// 工作模式能力包注册表。
    pub modes: Arc<ModeRegistry>,
    /// 所有 AgentLoop 共享的统一运行时。
    pub loop_runtime: Arc<LoopRuntime>,
    /// AgentLoop 统一组合根（普通/注入/子代理/团队/Cron/后台循环共用）。
    pub loop_factory: Arc<AgentLoopFactory>,
    /// 统一会话调度器（Inbox/后台/子代理/团队/Cron/问题恢复统一唤醒）。
    pub session_runner: Arc<dyn SessionRunner>,
    /// 任务级 Git worktree 管理器端口。
    pub worktree: Arc<dyn WorktreeManager>,
    /// 后台任务管理端口。
    pub background: Arc<dyn BackgroundTaskManager>,
    /// 共享用户提问代理（工具等待与 RPC 回答共用）。
    pub questions: Arc<QuestionBroker>,
    /// 共享 Hook 注册表（普通 turn、注入 turn 与工具执行器共用）。
    pub hooks: Arc<HookRegistry>,
    /// 持久终端会话监督器（多会话 PTY / 后台终端 / 守护进程模式）。
    pub terminal_sessions: Arc<dyn TerminalSessionSupervisor>,
    /// 事件触发任务服务（Hook 事件 → 注入提示词并唤醒会话）。
    pub event_triggers: Arc<dyn EventTriggerService>,
    /// 工作区文件搜索端口（客户端文件补全等只读查询）。
    pub workspace_searcher: Arc<dyn WorkspaceFileSearcher>,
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
        let subsystem = build_loop_subsystem(LoopSubsystemInput {
            repositories: &repositories,
            provider: &provider,
            telemetry: Arc::clone(&telemetry_setup.sink),
            settings: Arc::clone(&provider_settings),
        });
        let loop_runtime = Arc::new(subsystem.runtime);
        let runtime_tools = build_tool_runtime(ToolRuntimeInput {
            repositories: &repositories,
            provider: &provider,
            settings: &provider_settings,
            approvals: &approvals,
            turns: &subsystem.turns,
            loop_runtime: &loop_runtime,
        });
        let assembled = into_assembled(AssembledInput {
            repositories,
            provider,
            settings,
            approvals,
            loop_runtime,
            turns: subsystem.turns,
            checkpoints: subsystem.checkpoints,
            tools: runtime_tools,
            telemetry_guard: telemetry_setup.guard,
        });
        Ok(Self::from_assembled(assembled))
    }

    fn from_assembled(parts: HarnessAssembled) -> Self {
        let runtime = parts.loop_runtime;
        let settings_provider: Arc<dyn SettingsProvider> = parts.settings.clone();
        let terminal_sessions: Arc<dyn TerminalSessionSupervisor> =
            Arc::new(InProcessTerminalSessionSupervisor::new(
                settings_provider,
                Arc::clone(&runtime.clock),
                Arc::clone(&runtime.ids),
            ));
        let event_triggers: Arc<dyn EventTriggerService> =
            Arc::new(DefaultEventTriggerService::new(
                parts.repositories.clone(),
                Arc::clone(&parts.session_runner),
                Arc::clone(&runtime.clock),
                Arc::clone(&runtime.ids),
            ));
        parts
            .hooks
            .register(Arc::new(EventTriggerListener::new(Arc::clone(
                &event_triggers,
            ))));
        Self {
            provider: parts.provider,
            tools: parts.tools,
            cron: parts.cron,
            team: parts.team,
            approvals: parts.approvals,
            policy: parts.policy,
            executor: parts.executor,
            context: Arc::clone(&runtime.context),
            estimator: Arc::clone(&runtime.estimator),
            budget_planner: Arc::clone(&runtime.budget_planner),
            prompt_cache: Arc::clone(&runtime.prompt_cache),
            compaction: Arc::clone(&runtime.compaction),
            compaction_trigger: Arc::clone(&runtime.compaction_trigger),
            settings: parts.settings,
            turns: parts.turns,
            checkpoints: parts.checkpoints,
            telemetry: Arc::clone(&runtime.telemetry),
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            repositories: parts.repositories,
            environment_resolver: parts.environment_resolver,
            cost_recorder: Arc::clone(&runtime.cost_recorder),
            budget: Arc::clone(&runtime.budget),
            agents: Arc::clone(&runtime.agents),
            modes: Arc::clone(&runtime.modes),
            loop_runtime: runtime,
            loop_factory: parts.loop_factory,
            session_runner: parts.session_runner,
            worktree: parts.worktree,
            background: parts.background,
            questions: parts.questions,
            hooks: parts.hooks,
            terminal_sessions,
            event_triggers,
            workspace_searcher: Arc::new(IgnoreWorkspaceFileSearcher),
            telemetry_guard: parts.telemetry_guard,
        }
    }

    /// 返回当前生效设置快照；配置热加载成功后读取到新代际。
    pub fn current_settings(&self) -> Arc<HarnessSettings> {
        self.settings.snapshot()
    }

    /// 会话空闲时在后台启动注入 turn 续跑；忙碌时跳过（已写入的 tool result 会在当前或下一 turn 被读取）。
    pub fn spawn_resume_turn(&self, session_id: impl Into<String>) {
        let session_id = session_id.into();
        self.session_runner
            .request_wake(&session_id, WakeSource::QuestionResume);
    }
}

struct LoopSubsystemInput<'a> {
    repositories: &'a Repositories,
    provider: &'a Arc<dyn ChatProvider>,
    telemetry: Arc<dyn TelemetrySink>,
    settings: Arc<dyn SettingsProvider>,
}

struct LoopSubsystem {
    runtime: LoopRuntime,
    turns: Arc<TurnRegistry>,
    checkpoints: Arc<dyn CheckpointManager>,
}

fn build_loop_subsystem(input: LoopSubsystemInput<'_>) -> LoopSubsystem {
    let skills: Arc<dyn SkillCatalog> = Arc::new(FileSkillCatalog::user_default());
    let modes = Arc::new(ModeRegistry::builtin());
    let agents = Arc::new(AgentRegistry::builtin());
    let instruction_settings = Arc::clone(&input.settings);
    let mut runtime = LoopRuntime::assemble(LoopRuntimeDeps {
        provider: input.provider,
        repositories: input.repositories,
        telemetry: input.telemetry,
        skills,
        modes,
        agents,
    });
    runtime.instructions_loader =
        Arc::new(FileProjectInstructionsLoader::new().with_settings(instruction_settings));
    let turns = build_turns(input.repositories, &runtime.clock);
    let checkpoints: Arc<dyn CheckpointManager> =
        Arc::new(DefaultCheckpointManager::new(CheckpointManagerDeps {
            repositories: input.repositories.clone(),
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            backend: Arc::new(GitShadowWorkspaceSnapshotBackend::new(
                default_app_data_dir(),
            )),
            settings: input.settings,
            scope_resolver: Arc::clone(&runtime.scope_resolver),
            turns: Arc::clone(&turns),
        }));
    runtime.checkpoints = Arc::clone(&checkpoints);
    LoopSubsystem {
        runtime,
        turns,
        checkpoints,
    }
}

struct ToolRuntimeInput<'a> {
    repositories: &'a Repositories,
    provider: &'a Arc<dyn ChatProvider>,
    settings: &'a Arc<dyn SettingsProvider>,
    approvals: &'a Arc<dyn ApprovalGateway>,
    turns: &'a Arc<TurnRegistry>,
    loop_runtime: &'a Arc<LoopRuntime>,
}

struct ToolRuntime {
    questions: Arc<QuestionBroker>,
    environment_resolver: Arc<ExecutionEnvironmentResolver>,
    policy: Arc<dyn PolicyEvaluator>,
    worktree: Arc<dyn WorktreeManager>,
    hooks: Arc<HookRegistry>,
    tools: super::tools::AssembledTools,
    executor: Arc<dyn ToolExecutor>,
    loop_factory: Arc<AgentLoopFactory>,
    session_runner: Arc<dyn SessionRunner>,
}

fn build_tool_runtime(input: ToolRuntimeInput<'_>) -> ToolRuntime {
    let questions = Arc::new(QuestionBroker::new(
        input.repositories,
        Arc::clone(&input.loop_runtime.clock),
        Arc::clone(&input.loop_runtime.ids),
    ));
    let environment_resolver = build_environment_resolver(input.repositories);
    let policy = build_policy(Arc::clone(input.settings));
    let worktree = build_worktree_manager(
        input.repositories,
        &input.loop_runtime.clock,
        input.settings,
    );
    let hooks = Arc::new(HookRegistry::builtin_with_settings(
        Arc::clone(&input.loop_runtime.telemetry),
        Arc::clone(input.settings),
    ));
    let registry = InMemoryToolRegistry::new();
    let default_tools: Arc<dyn ToolRegistry> = Arc::new(registry.clone());
    let loop_factory = Arc::new(AgentLoopFactory::new(AgentLoopFactoryDeps {
        runtime: Arc::clone(input.loop_runtime),
        repositories: input.repositories.clone(),
        provider: Arc::clone(input.provider),
        policy: Arc::clone(&policy),
        approvals: Arc::clone(input.approvals),
        settings: Arc::clone(input.settings),
        hooks: Arc::clone(&hooks),
        tools: Arc::clone(&default_tools),
    }));
    let session_runner: Arc<dyn SessionRunner> =
        Arc::new(DefaultSessionRunner::new(SessionRunnerDeps {
            factory: Arc::clone(&loop_factory),
            turns: Arc::clone(input.turns),
            repositories: input.repositories.clone(),
            scope_resolver: Arc::clone(&input.loop_runtime.scope_resolver),
            telemetry: Arc::clone(&input.loop_runtime.telemetry),
            clock: Arc::clone(&input.loop_runtime.clock),
        }));
    let tools = assemble_tools(
        ToolAssembly {
            repositories: input.repositories,
            settings: input.settings,
            approvals: input.approvals,
            turns: input.turns,
            clock: &input.loop_runtime.clock,
            worktree: &worktree,
            loop_runtime: input.loop_runtime,
            loop_factory: &loop_factory,
            session_runner: &session_runner,
            skills: &input.loop_runtime.skills,
            questions: &questions,
        },
        registry,
        Arc::clone(&default_tools),
    );
    let executor = assemble_tool_executor(ToolExecutorAssembly {
        repositories: input.repositories,
        tools: Arc::clone(&tools.tools),
        policy: Arc::clone(&policy),
        approvals: Arc::clone(input.approvals),
        settings: Arc::clone(input.settings),
        executions: Arc::clone(&environment_resolver),
        hooks: Arc::clone(&hooks),
        clock: Arc::clone(&input.loop_runtime.clock),
        ids: Arc::clone(&input.loop_runtime.ids),
        telemetry: Arc::clone(&input.loop_runtime.telemetry),
    });
    loop_factory.install_default_executor(Arc::clone(&executor));
    ToolRuntime {
        questions,
        environment_resolver,
        policy,
        worktree,
        hooks,
        tools,
        executor,
        loop_factory,
        session_runner,
    }
}

struct AssembledInput {
    repositories: Repositories,
    provider: Arc<dyn ChatProvider>,
    settings: Arc<LiveSettings>,
    approvals: Arc<dyn ApprovalGateway>,
    loop_runtime: Arc<LoopRuntime>,
    turns: Arc<TurnRegistry>,
    checkpoints: Arc<dyn CheckpointManager>,
    tools: ToolRuntime,
    telemetry_guard: Option<OtelGuard>,
}

fn into_assembled(input: AssembledInput) -> HarnessAssembled {
    HarnessAssembled {
        provider: input.provider,
        tools: input.tools.tools.tools,
        cron: input.tools.tools.cron,
        team: input.tools.tools.team,
        background: input.tools.tools.background,
        policy: input.tools.policy,
        executor: input.tools.executor,
        settings: input.settings,
        turns: input.turns,
        checkpoints: input.checkpoints,
        repositories: input.repositories,
        environment_resolver: input.tools.environment_resolver,
        loop_runtime: input.loop_runtime,
        loop_factory: input.tools.loop_factory,
        session_runner: input.tools.session_runner,
        worktree: input.tools.worktree,
        questions: input.tools.questions,
        approvals: input.approvals,
        hooks: input.tools.hooks,
        telemetry_guard: input.telemetry_guard,
    }
}

fn build_telemetry_setup(
    settings: &LiveSettings,
) -> Result<crate::harness::telemetry::TelemetrySetup, HarnessSettingsError> {
    build_telemetry(&settings.snapshot().telemetry)
        .map_err(|error| HarnessSettingsError::TelemetryInit(error.to_string()))
}
