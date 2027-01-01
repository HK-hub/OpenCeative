//! AgentLoop 统一组合根：所有生产循环共享同一运行时、策略、审批、Hooks 与默认执行器。
//!
//! 工厂只持有不可变/共享端口，不保存 turn 状态、不做 IO 编排，也不执行模型或工具；
//! 它的职责是把组合根依赖装配成 [`StateMachineAgentLoop`]，避免各子系统重复拼装
//! `AgentLoopDeps` 导致执行器、策略管道与作用域漂移。

use std::sync::{Arc, OnceLock};

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::tool_executor::ToolExecutor;
use crate::harness::tools::ToolRegistry;

use super::assembly::{LoopExecutorDeps, LoopParts, build_loop_executor};
use super::runtime::LoopRuntime;
use super::state_machine::StateMachineAgentLoop;

/// 构造 [`AgentLoopFactory`] 所需的共享端口集合。
pub struct AgentLoopFactoryDeps {
    /// 统一 Loop 运行时。
    pub runtime: Arc<LoopRuntime>,
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 规则/护栏策略评估器（可已包裹或未包裹，由执行器构造统一幂等处理）。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 运行期设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 共享 Hook 注册表。
    pub hooks: Arc<HookRegistry>,
    /// 默认工具注册表（全部内置/MCP 工具）。
    pub tools: Arc<dyn ToolRegistry>,
}

/// AgentLoop 统一组合根。
#[derive(Clone)]
pub struct AgentLoopFactory {
    runtime: Arc<LoopRuntime>,
    repositories: Repositories,
    provider: Arc<dyn ChatProvider>,
    policy: Arc<dyn PolicyEvaluator>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<dyn SettingsProvider>,
    hooks: Arc<HookRegistry>,
    tools: Arc<dyn ToolRegistry>,
    default_executor: Arc<OnceLock<Arc<dyn ToolExecutor>>>,
}

impl AgentLoopFactory {
    /// 以共享端口创建工厂。
    pub fn new(deps: AgentLoopFactoryDeps) -> Self {
        Self {
            runtime: deps.runtime,
            repositories: deps.repositories,
            provider: deps.provider,
            policy: deps.policy,
            approvals: deps.approvals,
            settings: deps.settings,
            hooks: deps.hooks,
            tools: deps.tools,
            default_executor: Arc::new(OnceLock::new()),
        }
    }

    /// 安装组合根构建的默认执行器；重复安装保持首次结果。
    pub fn install_default_executor(&self, executor: Arc<dyn ToolExecutor>) {
        let _ = self.default_executor.set(executor);
    }

    /// 当前 Provider（供 Hook 作用域等读取身份信息）。
    pub fn provider(&self) -> &Arc<dyn ChatProvider> {
        &self.provider
    }

    /// 当前运行期设置提供者。
    pub fn settings(&self) -> &Arc<dyn SettingsProvider> {
        &self.settings
    }

    /// 当前共享 Hook 注册表。
    pub fn hooks(&self) -> &Arc<HookRegistry> {
        &self.hooks
    }

    /// 默认工具注册表。
    pub fn tools(&self) -> &Arc<dyn ToolRegistry> {
        &self.tools
    }

    /// 共享审批网关（供无人值守等场景构造作用域包装器）。
    pub fn approvals(&self) -> &Arc<dyn ApprovalGateway> {
        &self.approvals
    }

    /// 构造默认 loop：复用组合根已安装的共享执行器；未安装时按需构建并缓存。
    pub fn build_default(&self) -> StateMachineAgentLoop {
        let executor = match self.default_executor.get() {
            Some(executor) => Arc::clone(executor),
            None => self.build_executor(
                Arc::clone(&self.tools),
                Arc::clone(&self.settings),
                Arc::clone(&self.approvals),
            ),
        };
        self.assemble(
            Arc::clone(&self.tools),
            executor,
            Arc::clone(&self.settings),
        )
    }

    /// 构造作用域 loop：替换工具表/设置/审批，其余共享端口保持一致。
    pub fn build_scoped(
        &self,
        tools: Arc<dyn ToolRegistry>,
        settings: Arc<dyn SettingsProvider>,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> StateMachineAgentLoop {
        let executor = self.build_executor(
            Arc::clone(&tools),
            Arc::clone(&settings),
            Arc::clone(&approvals),
        );
        self.assemble(tools, executor, settings)
    }

    fn build_executor(
        &self,
        tools: Arc<dyn ToolRegistry>,
        settings: Arc<dyn SettingsProvider>,
        approvals: Arc<dyn ApprovalGateway>,
    ) -> Arc<dyn ToolExecutor> {
        build_loop_executor(LoopExecutorDeps {
            repositories: &self.repositories,
            tools,
            policy: Arc::clone(&self.policy),
            approvals,
            settings,
            hooks: Arc::clone(&self.hooks),
            runtime: &self.runtime,
        })
    }

    fn assemble(
        &self,
        tools: Arc<dyn ToolRegistry>,
        executor: Arc<dyn ToolExecutor>,
        settings: Arc<dyn SettingsProvider>,
    ) -> StateMachineAgentLoop {
        StateMachineAgentLoop::from_parts(LoopParts {
            runtime: Arc::clone(&self.runtime),
            repositories: self.repositories.clone(),
            provider: Arc::clone(&self.provider),
            tools,
            executor,
            settings,
            hooks: Arc::clone(&self.hooks),
        })
    }
}
