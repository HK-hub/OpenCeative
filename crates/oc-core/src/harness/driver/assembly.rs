//! Driver 组合根：把显式依赖与统一 [`LoopRuntime`] 装配为 `StateMachineAgentLoop`。

use std::sync::Arc;

use crate::config_system::{ConfigResolver, ConfigService, DefaultConfigValidator};
use crate::domain::repositories::{Repositories, UnitOfWorkFactory};
use crate::harness::Harness;
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::{
    ConfigPermissionRuleWriter, PermissionRuleWriter, PolicyEvaluator, PolicyPipeline,
};
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::telemetry::TelemetrySink;
use crate::harness::tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutor, ToolExecutorDeps,
};
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::{RegistryToolCatalog, ToolRegistry};

use super::runtime::LoopRuntime;
use super::state_machine::StateMachineAgentLoop;

/// 构造 [`StateMachineAgentLoop`] 的显式依赖集合。
///
/// 基础设施端口由 [`LoopRuntime`] 注入；同一条构造路径服务于普通 turn、
/// 后台唤醒、Cron、Team 与 Subagent。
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
    runtime: &'a LoopRuntime,
    hooks: Arc<HookRegistry>,
}

impl StateMachineAgentLoop {
    /// 使用显式依赖与默认运行时构造 Loop（嵌入调用与测试便捷入口）。
    ///
    /// 组合根与注入 turn 必须使用 [`Self::with_runtime`] 注入共享运行时；
    /// 本构造器只为独立使用方构建一套默认适配器。
    pub fn new(deps: AgentLoopDeps) -> Self {
        let runtime = Arc::new(LoopRuntime::for_repositories(
            &deps.provider,
            &deps.repositories,
        ));
        Self::with_runtime(deps, runtime)
    }

    /// 使用指定统一运行时构造 Loop；所有端口均来自 `runtime`。
    pub fn with_runtime(deps: AgentLoopDeps, runtime: Arc<LoopRuntime>) -> Self {
        let executor = build_loop_executor(&deps, &runtime);
        Self {
            sessions: deps.repositories.sessions.clone(),
            unit_of_work: deps.repositories.unit_of_work.clone() as Arc<dyn UnitOfWorkFactory>,
            messages: deps.repositories.messages.clone(),
            events: deps.repositories.events.clone(),
            compactions: deps.repositories.compactions.clone(),
            run_snapshots: deps.repositories.run_snapshots.clone(),
            provider: deps.provider,
            context: Arc::clone(&runtime.context),
            estimator: Arc::clone(&runtime.estimator),
            memory_store: deps.repositories.memories.clone(),
            memory_retriever: Arc::clone(&runtime.memory_retriever),
            skills: Arc::clone(&runtime.skills),
            budget_planner: Arc::clone(&runtime.budget_planner),
            prompt_cache: Arc::clone(&runtime.prompt_cache),
            prompt_assembler: Arc::clone(&runtime.prompt_assembler),
            compaction: Arc::clone(&runtime.compaction),
            compaction_trigger: Arc::clone(&runtime.compaction_trigger),
            tools: deps.tools,
            executor,
            settings: deps.settings,
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            telemetry: Arc::clone(&runtime.telemetry),
            cost_recorder: Arc::clone(&runtime.cost_recorder),
            budget: Arc::clone(&runtime.budget),
            hooks: deps.hooks,
            failure_classifier: Arc::clone(&runtime.failure_classifier),
            recovery_policy: Arc::clone(&runtime.recovery_policy),
            scope_resolver: Arc::clone(&runtime.scope_resolver),
            instructions_loader: Arc::clone(&runtime.instructions_loader),
            environment_provider: Arc::clone(&runtime.environment_provider),
            todos: Arc::clone(&runtime.todos),
            inbox: deps.repositories.inbox.clone(),
            checkpoints: Arc::clone(&runtime.checkpoints),
            transient_events: Arc::clone(&runtime.transient_events)
                as Arc<dyn super::TransientEventSink>,
            memory_extractor: Arc::clone(&runtime.memory_extractor),
            goals: Arc::clone(&runtime.goal_manager),
            goal_continuation: Arc::clone(&runtime.goal_continuation),
        }
    }

    /// 从已装配的 [`Harness`] 克隆统一运行时与端口构造 Loop。
    pub fn from_harness(harness: &Harness) -> Self {
        let runtime = &harness.loop_runtime;
        Self {
            sessions: harness.repositories.sessions.clone(),
            unit_of_work: harness.repositories.unit_of_work.clone() as Arc<dyn UnitOfWorkFactory>,
            messages: harness.repositories.messages.clone(),
            events: harness.repositories.events.clone(),
            compactions: harness.repositories.compactions.clone(),
            run_snapshots: harness.repositories.run_snapshots.clone(),
            provider: Arc::clone(&harness.provider),
            context: Arc::clone(&runtime.context),
            estimator: Arc::clone(&runtime.estimator),
            memory_store: harness.repositories.memories.clone(),
            memory_retriever: Arc::clone(&runtime.memory_retriever),
            skills: Arc::clone(&runtime.skills),
            budget_planner: Arc::clone(&runtime.budget_planner),
            prompt_cache: Arc::clone(&runtime.prompt_cache),
            prompt_assembler: Arc::clone(&runtime.prompt_assembler),
            compaction: Arc::clone(&runtime.compaction),
            compaction_trigger: Arc::clone(&runtime.compaction_trigger),
            tools: Arc::clone(&harness.tools),
            executor: Arc::clone(&harness.executor),
            settings: Arc::clone(&harness.settings) as Arc<dyn SettingsProvider>,
            clock: Arc::clone(&runtime.clock),
            ids: Arc::clone(&runtime.ids),
            telemetry: Arc::clone(&runtime.telemetry),
            cost_recorder: Arc::clone(&runtime.cost_recorder),
            budget: Arc::clone(&runtime.budget),
            hooks: Arc::clone(&harness.hooks),
            failure_classifier: Arc::clone(&runtime.failure_classifier),
            recovery_policy: Arc::clone(&runtime.recovery_policy),
            scope_resolver: Arc::clone(&runtime.scope_resolver),
            instructions_loader: Arc::clone(&runtime.instructions_loader),
            environment_provider: Arc::clone(&runtime.environment_provider),
            todos: Arc::clone(&runtime.todos),
            inbox: harness.repositories.inbox.clone(),
            checkpoints: Arc::clone(&runtime.checkpoints),
            transient_events: Arc::clone(&runtime.transient_events)
                as Arc<dyn super::TransientEventSink>,
            memory_extractor: Arc::clone(&runtime.memory_extractor),
            goals: Arc::clone(&runtime.goal_manager),
            goal_continuation: Arc::clone(&runtime.goal_continuation),
        }
    }
}

fn build_loop_executor(deps: &AgentLoopDeps, runtime: &Arc<LoopRuntime>) -> Arc<dyn ToolExecutor> {
    let policy: Arc<dyn PolicyEvaluator> =
        Arc::new(PolicyPipeline::builtin(Arc::clone(&deps.policy)));
    assemble_executor(ExecutorParts {
        repositories: &deps.repositories,
        tools: Arc::clone(&deps.tools),
        policy,
        approvals: Arc::clone(&deps.approvals),
        settings: Arc::clone(&deps.settings),
        runtime: runtime.as_ref(),
        hooks: Arc::clone(&deps.hooks),
    })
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
    let clock: Arc<dyn Clock> = Arc::clone(&parts.runtime.clock);
    let ids: Arc<dyn IdGenerator> = Arc::clone(&parts.runtime.ids);
    let telemetry: Arc<dyn TelemetrySink> = Arc::clone(&parts.runtime.telemetry);
    let permission_service = Arc::new(ConfigService::new(
        parts.repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    let permission_rules: Arc<dyn PermissionRuleWriter> = Arc::new(
        ConfigPermissionRuleWriter::new(parts.repositories.configs.clone(), permission_service),
    );
    let executor: Arc<dyn ToolExecutor> = Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
        tool_catalog: Arc::new(RegistryToolCatalog::new(Arc::clone(&parts.tools))),
        tools: parts.tools,
        policy: parts.policy,
        approvals: parts.approvals,
        permission_rules,
        executions: environment_resolver,
        validator: Arc::new(JsonSchemaValidator),
        result_policy,
        events: parts.repositories.events.clone(),
        approval_store: Some(parts.repositories.approvals.clone()),
        clock,
        ids,
        telemetry,
        shell_resolver: Arc::new(crate::harness::terminal::SystemShellResolver::default()),
        hooks: parts.hooks,
    }));
    executor
}
