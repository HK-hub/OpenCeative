//! Cron 调度运行时依赖集合：由组合根装配后注入调度器。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::driver::LoopRuntime;
use crate::harness::driver::TurnRegistry;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::tools::ToolRegistry;

/// 定时任务触发 turn 所需的已装配端口集合。
#[derive(Clone)]
pub struct CronRuntime {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 工具注册表（含定时任务工具，供调度触发的 turn 调用）。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 每会话单活 turn 登记表。
    pub turns: Arc<TurnRegistry>,
    /// 共享 Hook 注册表（定时触发的 turn 与普通 turn 共用）。
    pub hooks: Arc<HookRegistry>,
    /// 统一 Loop 运行时（定时触发与普通 turn 共用端口）。
    pub loop_runtime: Arc<LoopRuntime>,
}
