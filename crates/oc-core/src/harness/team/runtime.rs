//! 团队运行时依赖集合：由组合根装配并注入默认团队管理器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::clock::Clock;
use crate::harness::driver::LoopRuntime;
use crate::harness::driver::TurnRegistry;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::settings::{HarnessSettings, SettingsProvider};
use crate::harness::tools::ToolRegistry;

use super::settings::TeamSettings;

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
    /// 运行期设置提供者（含团队配置）。
    pub settings: Arc<dyn SettingsProvider>,
    /// 时钟端口。
    pub clock: Arc<dyn Clock>,
    /// 共享 Hook 注册表（teammate 与 lead 注入 turn 共用）。
    pub hooks: Arc<HookRegistry>,
    /// 统一 Loop 运行时（teammate 与 lead 注入 turn 共用端口）。
    pub loop_runtime: Arc<LoopRuntime>,
}

impl TeamRuntime {
    /// 返回当前生效设置快照；配置热更新对后续团队操作可见。
    pub fn current_settings(&self) -> Arc<HarnessSettings> {
        self.settings.snapshot()
    }

    /// 返回当前生效团队设置（`TeamSettings` 为 Copy 值对象）。
    pub fn team(&self) -> TeamSettings {
        self.settings.snapshot().team
    }
}
