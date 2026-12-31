//! 基于 `AgentRun` 状态机的 Agent Loop 实现声明。

use std::sync::Arc;

use oc_protocol::TurnStartResult;
use tokio::sync::watch;

use crate::domain::repositories::{
    CompactionRepository, EventRepository, MessageRepository, RunSnapshotRepository,
    SessionInboxRepository, SessionRepository, SessionTodoRepository, UnitOfWorkFactory,
};
use crate::harness::budget::BudgetManager;
use crate::harness::checkpoint::CheckpointManager;
use crate::harness::compaction::{CompactionEngine, CompactionTrigger};
use crate::harness::context::{ContextAssembler, ContextBudgetPlanner, PromptCacheStrategy};
use crate::harness::context::{EnvironmentContextProvider, ProjectInstructionsLoader};
use crate::harness::error::HarnessError;
use crate::harness::goal::{GoalContinuationPolicy, GoalManager};
use crate::harness::hooks::HookRegistry;
use crate::harness::memory::{MemoryExtractor, MemoryRetriever, MemoryStore};
use crate::harness::prompt_input::PromptInputResolver;
use crate::harness::prompts::PromptAssembler;
use crate::harness::provider::{ChatProvider, CostRecorder};
use crate::harness::recovery::{FailureClassifier, RecoveryPolicy};
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;
use crate::harness::tool_executor::ToolExecutor;
use crate::harness::tools::ToolRegistry;

use super::ports::AgentLoop;
use super::transient::TransientEventSink;
use super::types::{AgentLoopFuture, LoopRequest};

/// 基于 `AgentRun` 状态机的 Agent Loop 实现。
#[derive(Clone)]
pub struct StateMachineAgentLoop {
    pub(super) sessions: Arc<dyn SessionRepository>,
    pub(super) unit_of_work: Arc<dyn UnitOfWorkFactory>,
    pub(super) messages: Arc<dyn MessageRepository>,
    pub(super) events: Arc<dyn EventRepository>,
    pub(super) compactions: Arc<dyn CompactionRepository>,
    pub(super) run_snapshots: Arc<dyn RunSnapshotRepository>,
    pub(super) provider: Arc<dyn ChatProvider>,
    pub(super) context: Arc<dyn ContextAssembler>,
    pub(super) estimator: Arc<dyn crate::harness::context::TokenEstimator>,
    pub(super) memory_store: Arc<dyn MemoryStore>,
    pub(super) memory_retriever: Arc<dyn MemoryRetriever>,
    pub(super) skills: Arc<dyn crate::harness::skills::SkillCatalog>,
    pub(super) budget_planner: Arc<dyn ContextBudgetPlanner>,
    pub(super) prompt_cache: Arc<dyn PromptCacheStrategy>,
    pub(super) prompt_assembler: Arc<dyn PromptAssembler>,
    pub(super) prompt_input: Arc<dyn PromptInputResolver>,
    pub(super) compaction: Arc<dyn CompactionEngine>,
    pub(super) compaction_trigger: Arc<dyn CompactionTrigger>,
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) executor: Arc<dyn ToolExecutor>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) clock: Arc<dyn crate::harness::clock::Clock>,
    pub(super) ids: Arc<dyn crate::harness::clock::IdGenerator>,
    pub(super) telemetry: Arc<dyn TelemetrySink>,
    pub(super) cost_recorder: Arc<CostRecorder>,
    pub(super) budget: Arc<dyn BudgetManager>,
    pub(super) hooks: Arc<HookRegistry>,
    pub(super) failure_classifier: Arc<dyn FailureClassifier>,
    pub(super) recovery_policy: Arc<dyn RecoveryPolicy>,
    pub(super) scope_resolver: Arc<dyn SessionSettingsResolver>,
    pub(super) instructions_loader: Arc<dyn ProjectInstructionsLoader>,
    pub(super) environment_provider: Arc<dyn EnvironmentContextProvider>,
    pub(super) todos: Arc<dyn SessionTodoRepository>,
    pub(super) inbox: Arc<dyn SessionInboxRepository>,
    pub(super) checkpoints: Arc<dyn CheckpointManager>,
    pub(super) transient_events: Arc<dyn TransientEventSink>,
    pub(super) memory_extractor: Arc<dyn MemoryExtractor>,
    pub(super) goals: Arc<dyn GoalManager>,
    pub(super) goal_continuation: Arc<dyn GoalContinuationPolicy>,
}

impl StateMachineAgentLoop {
    /// 注入自定义失败分类器与恢复策略（测试或扩展运行时使用）。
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

impl AgentLoop for StateMachineAgentLoop {
    fn run(
        &self,
        request: LoopRequest,
        cancel: watch::Receiver<bool>,
    ) -> AgentLoopFuture<'_, Result<TurnStartResult, HarnessError>> {
        Box::pin(async move { self.run_loop_request(request, cancel).await })
    }
}
