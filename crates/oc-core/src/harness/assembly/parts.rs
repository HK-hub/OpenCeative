//! 装配过程使用的中间结构：把构造各组件所需的依赖显式分组，避免函数参数超过 5 个。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::background::BackgroundTaskManager;
use crate::harness::checkpoint::CheckpointManager;
use crate::harness::clock::Clock;
use crate::harness::cron::CronScheduler;
use crate::harness::driver::AgentLoopFactory;
use crate::harness::driver::LoopRuntime;
use crate::harness::driver::TurnRegistry;
use crate::harness::execution::ExecutionEnvironmentResolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::question::QuestionBroker;
use crate::harness::settings::{LiveSettings, SettingsProvider};
use crate::harness::skills::SkillCatalog;
use crate::harness::team::TeamManager;
use crate::harness::telemetry::OtelGuard;
use crate::harness::tool_executor::ToolExecutor;
use crate::harness::tools::ToolRegistry;
use crate::harness::worktree::WorktreeManager;

/// 工具注册与运行时装配所需依赖。
pub(super) struct ToolAssembly<'a> {
    pub(super) repositories: &'a Repositories,
    pub(super) settings: &'a Arc<dyn SettingsProvider>,
    pub(super) approvals: &'a Arc<dyn ApprovalGateway>,
    pub(super) turns: &'a Arc<TurnRegistry>,
    pub(super) clock: &'a Arc<dyn Clock>,
    pub(super) worktree: &'a Arc<dyn WorktreeManager>,
    pub(super) loop_runtime: &'a Arc<LoopRuntime>,
    pub(super) loop_factory: &'a Arc<AgentLoopFactory>,
    pub(super) skills: &'a Arc<dyn SkillCatalog>,
    pub(super) questions: &'a Arc<QuestionBroker>,
}

/// 工具执行器装配所需依赖。
pub(super) struct ExecutorAssembly<'a> {
    pub(super) repositories: &'a Repositories,
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) policy: Arc<dyn PolicyEvaluator>,
    pub(super) approvals: Arc<dyn ApprovalGateway>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) runtime: &'a Arc<LoopRuntime>,
    pub(super) environment_resolver: Arc<ExecutionEnvironmentResolver>,
    pub(super) hooks: Arc<HookRegistry>,
}

/// 已完成装配、等待组合为 `Harness` 的组件集合。
pub(super) struct HarnessAssembled {
    pub(super) provider: Arc<dyn ChatProvider>,
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) cron: Arc<dyn CronScheduler>,
    pub(super) team: Arc<dyn TeamManager>,
    pub(super) policy: Arc<dyn PolicyEvaluator>,
    pub(super) executor: Arc<dyn ToolExecutor>,
    pub(super) settings: Arc<LiveSettings>,
    pub(super) turns: Arc<TurnRegistry>,
    pub(super) checkpoints: Arc<dyn CheckpointManager>,
    pub(super) repositories: Repositories,
    pub(super) environment_resolver: Arc<ExecutionEnvironmentResolver>,
    pub(super) loop_runtime: Arc<LoopRuntime>,
    pub(super) loop_factory: Arc<AgentLoopFactory>,
    pub(super) worktree: Arc<dyn WorktreeManager>,
    pub(super) background: Arc<dyn BackgroundTaskManager>,
    pub(super) questions: Arc<QuestionBroker>,
    pub(super) approvals: Arc<dyn ApprovalGateway>,
    pub(super) hooks: Arc<HookRegistry>,
    pub(super) telemetry_guard: Option<OtelGuard>,
}
