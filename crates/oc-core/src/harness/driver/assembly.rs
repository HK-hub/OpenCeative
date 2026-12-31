//! Driver 组合辅助：把显式依赖、共享运行时与统一执行器装配为 `StateMachineAgentLoop`。

use std::sync::Arc;

use crate::domain::repositories::{Repositories, UnitOfWorkFactory};
use crate::harness::Harness;
use crate::harness::approval::ApprovalGateway;
use crate::harness::build_environment_resolver;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::tool_executor::{ToolExecutor, ToolExecutorAssembly, assemble_tool_executor};
use crate::harness::tools::ToolRegistry;

use super::runtime::LoopRuntime;
use super::state_machine::StateMachineAgentLoop;

/// 构造 [`StateMachineAgentLoop`] 的显式依赖集合（测试与嵌入式入口共用）。
///
/// 生产组合根通过 `AgentLoopFactory` 构造循环；本结构保留给无法访问
/// `Harness` 的独立调用方与测试，内部同样走统一执行器与幂等策略管道。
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

/// 构造共享工具执行器所需的端口集合（不含 Provider）。
pub(super) struct LoopExecutorDeps<'a> {
    pub(super) repositories: &'a Repositories,
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) policy: Arc<dyn PolicyEvaluator>,
    pub(super) approvals: Arc<dyn ApprovalGateway>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) hooks: Arc<HookRegistry>,
    pub(super) runtime: &'a Arc<LoopRuntime>,
}

/// 从共享运行时与端口构造循环所需的完整字段集合。
pub(super) struct LoopParts {
    pub(super) runtime: Arc<LoopRuntime>,
    pub(super) repositories: Repositories,
    pub(super) provider: Arc<dyn ChatProvider>,
    pub(super) tools: Arc<dyn ToolRegistry>,
    pub(super) executor: Arc<dyn ToolExecutor>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) hooks: Arc<HookRegistry>,
}

impl StateMachineAgentLoop {
    /// 使用显式依赖与默认运行时构造 Loop（独立嵌入与测试入口）。
    pub fn new(deps: AgentLoopDeps) -> Self {
        let runtime = Arc::new(LoopRuntime::for_repositories(
            &deps.provider,
            &deps.repositories,
        ));
        Self::with_runtime(deps, runtime)
    }

    /// 使用指定统一运行时构造 Loop；执行器经统一逻辑构造且策略管道幂等。
    pub fn with_runtime(deps: AgentLoopDeps, runtime: Arc<LoopRuntime>) -> Self {
        let executor = build_loop_executor(LoopExecutorDeps {
            repositories: &deps.repositories,
            tools: Arc::clone(&deps.tools),
            policy: Arc::clone(&deps.policy),
            approvals: Arc::clone(&deps.approvals),
            settings: Arc::clone(&deps.settings),
            hooks: Arc::clone(&deps.hooks),
            runtime: &runtime,
        });
        Self::from_parts(LoopParts {
            runtime,
            repositories: deps.repositories,
            provider: deps.provider,
            tools: deps.tools,
            executor,
            settings: deps.settings,
            hooks: deps.hooks,
        })
    }

    /// 从已装配的 [`Harness`] 复用统一工厂构造默认循环（共享执行器/策略/Hooks）。
    pub fn from_harness(harness: &Harness) -> Self {
        harness.loop_factory.build_default()
    }

    pub(super) fn from_parts(parts: LoopParts) -> Self {
        let runtime = parts.runtime;
        Self {
            sessions: parts.repositories.sessions.clone(),
            unit_of_work: parts.repositories.unit_of_work.clone() as Arc<dyn UnitOfWorkFactory>,
            messages: parts.repositories.messages.clone(),
            events: parts.repositories.events.clone(),
            compactions: parts.repositories.compactions.clone(),
            run_snapshots: parts.repositories.run_snapshots.clone(),
            provider: parts.provider,
            context: Arc::clone(&runtime.context),
            estimator: Arc::clone(&runtime.estimator),
            memory_store: parts.repositories.memories.clone(),
            memory_retriever: Arc::clone(&runtime.memory_retriever),
            skills: Arc::clone(&runtime.skills),
            budget_planner: Arc::clone(&runtime.budget_planner),
            prompt_cache: Arc::clone(&runtime.prompt_cache),
            prompt_assembler: Arc::clone(&runtime.prompt_assembler),
            prompt_input: Arc::clone(&runtime.prompt_input),
            compaction: Arc::clone(&runtime.compaction),
            compaction_trigger: Arc::clone(&runtime.compaction_trigger),
            tools: parts.tools,
            executor: parts.executor,
            settings: parts.settings,
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            telemetry: Arc::clone(&runtime.telemetry),
            cost_recorder: Arc::clone(&runtime.cost_recorder),
            budget: Arc::clone(&runtime.budget),
            hooks: parts.hooks,
            failure_classifier: Arc::clone(&runtime.failure_classifier),
            recovery_policy: Arc::clone(&runtime.recovery_policy),
            scope_resolver: Arc::clone(&runtime.scope_resolver),
            instructions_loader: Arc::clone(&runtime.instructions_loader),
            environment_provider: Arc::clone(&runtime.environment_provider),
            todos: Arc::clone(&runtime.todos),
            inbox: parts.repositories.inbox.clone(),
            checkpoints: Arc::clone(&runtime.checkpoints),
            transient_events: Arc::clone(&runtime.transient_events)
                as Arc<dyn super::TransientEventSink>,
            memory_extractor: Arc::clone(&runtime.memory_extractor),
            goals: Arc::clone(&runtime.goal_manager),
            goal_continuation: Arc::clone(&runtime.goal_continuation),
        }
    }
}

/// 构造统一工具执行器：委托共享装配函数，保证默认/作用域执行器只有一套实现。
pub(super) fn build_loop_executor(deps: LoopExecutorDeps<'_>) -> Arc<dyn ToolExecutor> {
    let executions = build_environment_resolver(deps.repositories);
    assemble_tool_executor(ToolExecutorAssembly {
        repositories: deps.repositories,
        tools: deps.tools,
        policy: deps.policy,
        approvals: deps.approvals,
        settings: deps.settings,
        executions,
        hooks: deps.hooks,
        clock: Arc::clone(&deps.runtime.clock),
        ids: Arc::clone(&deps.runtime.ids),
        telemetry: Arc::clone(&deps.runtime.telemetry),
    })
}
