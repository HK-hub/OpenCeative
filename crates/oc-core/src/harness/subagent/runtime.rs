//! 子代理共享端口集合：由组合根注入，后台唤醒父会话复用同一套端口。

use std::sync::Arc;

use crate::domain::repositories::Repositories;
use crate::harness::approval::ApprovalGateway;
use crate::harness::driver::AgentLoopFactory;
use crate::harness::session_runner::SessionRunner;
use crate::harness::tools::ToolRegistry;
use crate::harness::worktree::WorktreeManager;

/// 子代理运行时端口集合。
#[derive(Clone)]
pub struct SubagentRuntime {
    /// 仓储集合（会话/消息/事件/快照/账单等）。
    pub repositories: Repositories,
    /// 完整工具注册表（子循环再经白名单过滤）。
    pub tools: Arc<dyn ToolRegistry>,
    /// 审批网关（子代理工具调用同样进入审批管线）。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 统一 Loop 工厂（子代理作用域循环共用运行时/执行器/策略/Hooks）。
    pub loop_factory: Arc<AgentLoopFactory>,
    /// 统一会话调度器（后台完成通知统一唤醒父会话）。
    pub session_runner: Arc<dyn SessionRunner>,
    /// worktree 管理器（`isolation=worktree` 的子代理创建/结算使用；缺失时 fail closed）。
    pub worktrees: Option<Arc<dyn WorktreeManager>>,
}
