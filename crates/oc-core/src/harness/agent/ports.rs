//! Agent 端口：把「Agent 定义」编译成可运行的 `AgentLoop`。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::driver::AgentLoop;
use crate::harness::driver::LoopRuntime;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::SettingsProvider;
use crate::harness::tools::ToolRegistry;

use super::types::AgentDefinition;
use super::types::AgentKind;

/// 组装 AgentLoop 所需的全部端口；组合根负责填充，Agent 实现不得自行构造 IO。
pub struct AgentBuildContext {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表（白名单过滤前）。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 基础运行设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 共享 Hook 注册表（与主循环、执行器使用同一实例）。
    pub hooks: Arc<HookRegistry>,
    /// 统一 Loop 运行时（由组合根注入，Agent 实现不得自行构造）。
    pub runtime: Arc<LoopRuntime>,
}

/// Agent 端口：同一份定义可以反复构建新的 `AgentLoop`。
pub trait Agent: Send + Sync {
    /// Agent 种类。
    fn kind(&self) -> AgentKind;
    /// Agent 定义。
    fn definition(&self) -> &AgentDefinition;
    /// 构建可运行的循环。
    fn build_loop(&self) -> Arc<dyn AgentLoop>;
}
