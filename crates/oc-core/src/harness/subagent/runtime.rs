//! 子代理共享端口集合：由组合根注入，后台唤醒父会话复用同一套端口。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::driver::LoopRuntime;
use crate::harness::driver::TurnRegistry;
use crate::harness::hooks::HookRegistry;
use crate::harness::policy::PolicyEvaluator;
use crate::harness::provider::ChatProvider;
use crate::harness::tools::ToolRegistry;

/// 子代理运行时端口集合。
#[derive(Clone)]
pub struct SubagentRuntime {
    /// 仓储集合（会话/消息/事件/快照/账单等）。
    pub repositories: Repositories,
    /// 模型 Provider。
    pub provider: Arc<dyn ChatProvider>,
    /// 完整工具注册表（子循环再经白名单过滤）。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器（子代理不得放宽父级策略）。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关（子代理工具调用同样进入审批管线）。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 每会话单活 turn 注册表（后台完成通知唤醒父会话时使用）。
    pub turns: Arc<TurnRegistry>,
    /// 共享 Hook 注册表（子代理与父会话注入 turn 共用）。
    pub hooks: Arc<HookRegistry>,
    /// 统一 Loop 运行时（子代理循环与父会话共用端口）。
    pub loop_runtime: Arc<LoopRuntime>,
}
