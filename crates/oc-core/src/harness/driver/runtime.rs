//! AgentLoop 统一运行时：集中持有所有可替换基础设施端口与扩展点。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::{Repositories, SessionTodoRepository};
use crate::harness::agent::AgentRegistry;
use crate::harness::budget::{BudgetManager, InMemoryBudgetManager};
use crate::harness::checkpoint::{CheckpointManager, NoopCheckpointManager};
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, CompactionEngineDeps, CompactionTrigger, DefaultCompactionEngine,
    ProviderSummaryGenerator, RecentTokenCutPointSelector, ThresholdCompactionTrigger,
};
use crate::harness::context::{
    ContextAssembler, ContextBudgetPlanner, DefaultContextAssembler, DefaultContextBudgetPlanner,
    DefaultPromptCacheStrategy, EnvironmentContextProvider, FileProjectInstructionsLoader,
    ProjectInstructionsLoader, PromptCacheStrategy, SystemEnvironmentContextProvider,
    TiktokenTokenEstimator, TokenEstimator,
};
use crate::harness::credentials::CompositeCredentialProvider;
use crate::harness::goal::{
    DefaultGoalManager, GoalContinuationPolicy, GoalManager, ModelReportedContinuationPolicy,
};
use crate::harness::memory::{
    ConfigOpenAiEmbeddingProvider, EmbeddingProvider, HybridMemoryRetriever, MemoryExtractor,
    MemoryRetriever, ProviderMemoryExtractor,
};
use crate::harness::mode::ModeRegistry;
use crate::harness::prompt_input::{
    DefaultPromptInputResolver, FileCommandCatalog, PromptInputResolver,
};
use crate::harness::prompts::{PromptAssembler, TemplatePromptAssembler};
use crate::harness::provider::{ChatProvider, CostRecorder, build_persistent_cost_recorder};
use crate::harness::recovery::{
    DefaultFailureClassifier, DefaultRecoveryPolicy, FailureClassifier, RecoveryPolicy,
};
use crate::harness::session_scope::{ConfigScopeResolver, SessionSettingsResolver};
use crate::harness::skills::{FileSkillCatalog, SkillCatalog};
use crate::harness::telemetry::{InMemoryTelemetry, TelemetrySink};
use crate::harness::tools::{StdWorkspaceFs, WorkspaceFs};

use super::transient::TransientEventBus;

/// 构造 [`LoopRuntime`] 所需的共享基础设施依赖。
pub struct LoopRuntimeDeps<'a> {
    /// 模型 Provider。
    pub provider: &'a Arc<dyn ChatProvider>,
    /// 仓储集合。
    pub repositories: &'a Repositories,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 技能目录。
    pub skills: Arc<dyn SkillCatalog>,
    /// 模式注册表。
    pub modes: Arc<ModeRegistry>,
    /// Agent 画像注册表。
    pub agents: Arc<AgentRegistry>,
}

/// AgentLoop 的统一运行时；普通 turn 与后台/定时/子代理/团队注入 turn 共用。
pub struct LoopRuntime {
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器端口。
    pub ids: Arc<dyn IdGenerator>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
    /// 上下文组装器。
    pub context: Arc<dyn ContextAssembler>,
    /// Token 估算器。
    pub estimator: Arc<dyn TokenEstimator>,
    /// 上下文预算规划器。
    pub budget_planner: Arc<dyn ContextBudgetPlanner>,
    /// Prompt Cache 策略。
    pub prompt_cache: Arc<dyn PromptCacheStrategy>,
    /// 系统提示词分节装配器（每模型步按需重算变化 section）。
    pub prompt_assembler: Arc<dyn PromptAssembler>,
    /// 多模态提示词输入解析端口（@文件/$Skill/斜杠命令）。
    pub prompt_input: Arc<dyn PromptInputResolver>,
    /// 压缩引擎。
    pub compaction: Arc<dyn CompactionEngine>,
    /// 自动压缩触发策略。
    pub compaction_trigger: Arc<dyn CompactionTrigger>,
    /// 成本记账器。
    pub cost_recorder: Arc<CostRecorder>,
    /// Run 预算管理器。
    pub budget: Arc<dyn BudgetManager>,
    /// 技能目录。
    pub skills: Arc<dyn SkillCatalog>,
    /// 失败分类器。
    pub failure_classifier: Arc<dyn FailureClassifier>,
    /// 错误恢复策略。
    pub recovery_policy: Arc<dyn RecoveryPolicy>,
    /// 会话作用域设置解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// 项目指令加载器。
    pub instructions_loader: Arc<dyn ProjectInstructionsLoader>,
    /// 环境上下文提供者。
    pub environment_provider: Arc<dyn EnvironmentContextProvider>,
    /// 会话待办仓储。
    pub todos: Arc<dyn SessionTodoRepository>,
    /// 模式注册表。
    pub modes: Arc<ModeRegistry>,
    /// Agent 画像注册表。
    pub agents: Arc<AgentRegistry>,
    /// 瞬时事件总线（流式增量，不落库）。
    pub transient_events: Arc<TransientEventBus>,
    /// 长期记忆检索端口（词面 + 可选语义混合）。
    pub memory_retriever: Arc<dyn MemoryRetriever>,
    /// Turn 后自动提炼长期记忆端口。
    pub memory_extractor: Arc<dyn MemoryExtractor>,
    /// 会话目标管理端口（Goal 子系统）。
    pub goal_manager: Arc<dyn GoalManager>,
    /// 目标续跑策略端口（默认模型报告 + 主机状态机）。
    pub goal_continuation: Arc<dyn GoalContinuationPolicy>,
    /// 会话检查点管理器；组合根注入默认实现，独立嵌入默认无操作。
    pub checkpoints: Arc<dyn CheckpointManager>,
}

impl LoopRuntime {
    /// 使用生产默认适配器构造运行时。
    pub fn for_repositories(provider: &Arc<dyn ChatProvider>, repositories: &Repositories) -> Self {
        let skills: Arc<dyn SkillCatalog> = Arc::new(FileSkillCatalog::user_default());
        Self::assemble(LoopRuntimeDeps {
            provider,
            repositories,
            telemetry: Arc::new(InMemoryTelemetry::new()),
            skills,
            modes: Arc::new(ModeRegistry::builtin()),
            agents: Arc::new(AgentRegistry::builtin()),
        })
    }

    /// 使用组合根提供的遥测、技能与注册表装配运行时。
    pub fn assemble(deps: LoopRuntimeDeps<'_>) -> Self {
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let estimator: Arc<dyn TokenEstimator> = Arc::new(TiktokenTokenEstimator::new());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let compaction = build_compaction_engine(&deps, Arc::clone(&estimator), Arc::clone(&clock));
        let services = build_runtime_services(&deps, Arc::clone(&clock), Arc::clone(&ids));
        let workspace_fs: Arc<dyn WorkspaceFs> = Arc::new(StdWorkspaceFs);
        let prompt_input: Arc<dyn PromptInputResolver> = Arc::new(DefaultPromptInputResolver::new(
            Arc::clone(&deps.skills),
            Arc::new(FileCommandCatalog::user_default()),
            workspace_fs,
        ));
        Self {
            clock: Arc::clone(&clock),
            ids: Arc::clone(&ids),
            cost_recorder: build_persistent_cost_recorder(
                Arc::clone(&deps.telemetry),
                deps.repositories.model_calls.clone(),
            ),
            telemetry: deps.telemetry,
            context,
            estimator,
            budget_planner: Arc::new(DefaultContextBudgetPlanner),
            prompt_cache: Arc::new(DefaultPromptCacheStrategy),
            prompt_assembler: Arc::new(TemplatePromptAssembler::new()),
            prompt_input,
            compaction,
            compaction_trigger: Arc::new(ThresholdCompactionTrigger),
            budget: Arc::new(InMemoryBudgetManager::default()),
            skills: deps.skills,
            failure_classifier: Arc::new(DefaultFailureClassifier),
            recovery_policy: Arc::new(DefaultRecoveryPolicy),
            scope_resolver: services.scope_resolver,
            instructions_loader: Arc::new(FileProjectInstructionsLoader::new()),
            environment_provider: Arc::new(SystemEnvironmentContextProvider::new()),
            todos: deps.repositories.todos.clone(),
            modes: deps.modes,
            agents: deps.agents,
            transient_events: Arc::new(TransientEventBus::new()),
            memory_retriever: services.memory_retriever,
            memory_extractor: Arc::new(ProviderMemoryExtractor::new(Arc::clone(deps.provider))),
            goal_manager: services.goal_manager,
            goal_continuation: Arc::new(ModelReportedContinuationPolicy),
            checkpoints: Arc::new(NoopCheckpointManager),
        }
    }

    /// 替换失败分类器与恢复策略。
    pub fn with_recovery_ports(
        mut self,
        failure_classifier: Arc<dyn FailureClassifier>,
        recovery_policy: Arc<dyn RecoveryPolicy>,
    ) -> Self {
        self.failure_classifier = failure_classifier;
        self.recovery_policy = recovery_policy;
        self
    }
}

fn build_compaction_engine(
    deps: &LoopRuntimeDeps<'_>,
    estimator: Arc<dyn TokenEstimator>,
    clock: Arc<dyn Clock>,
) -> Arc<dyn CompactionEngine> {
    Arc::new(DefaultCompactionEngine::new(CompactionEngineDeps {
        messages: deps.repositories.messages.clone(),
        compactions: deps.repositories.compactions.clone(),
        estimator,
        cut_selector: Arc::new(RecentTokenCutPointSelector),
        summary_generator: Arc::new(ProviderSummaryGenerator::new(Arc::clone(deps.provider))),
        clock,
    }))
}

struct RuntimeServices {
    scope_resolver: Arc<dyn SessionSettingsResolver>,
    memory_retriever: Arc<dyn MemoryRetriever>,
    goal_manager: Arc<dyn GoalManager>,
}

fn build_runtime_services(
    deps: &LoopRuntimeDeps<'_>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
) -> RuntimeServices {
    let config: Arc<dyn ConfigResolver> = Arc::new(ConfigService::new(
        deps.repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    let scope_resolver: Arc<dyn SessionSettingsResolver> = Arc::new(ConfigScopeResolver::new(
        Arc::clone(&config),
        Arc::clone(&deps.modes),
        Arc::clone(&deps.agents),
    ));
    let embedder: Arc<dyn EmbeddingProvider> = Arc::new(ConfigOpenAiEmbeddingProvider::new(
        Arc::clone(&config),
        Arc::new(CompositeCredentialProvider::builtin()),
    ));
    let memory_retriever: Arc<dyn MemoryRetriever> = Arc::new(HybridMemoryRetriever::new(
        deps.repositories.memory_retriever.clone(),
        deps.repositories.memories.clone(),
        config,
        embedder,
    ));
    let goal_manager: Arc<dyn GoalManager> = Arc::new(DefaultGoalManager::new(
        deps.repositories.goals.clone(),
        Arc::clone(&clock),
        Arc::clone(&ids),
    ));
    RuntimeServices {
        scope_resolver,
        memory_retriever,
        goal_manager,
    }
}
