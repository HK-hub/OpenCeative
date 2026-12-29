//! 团队运行时依赖集合：由组合根装配并注入默认团队管理器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::Clock;
use crate::harness::driver::TurnRegistry;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::HarnessSettings;
use crate::harness::tools::ToolRegistry;

/// 团队与 teammate worker 所需的已装配端口集合。
#[derive(Clone)]
pub struct TeamRuntime {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 完整工具注册表（teammate 再经 board-scope 与白名单过滤）。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 每会话单活 turn 登记表。
    pub turns: Arc<TurnRegistry>,
    /// Harness 设置（含团队配置）。
    pub settings: Arc<HarnessSettings>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 共享 Hook 注册表（teammate 与 lead 注入 turn 共用）。
    pub hooks: Arc<HookRegistry>,
}
