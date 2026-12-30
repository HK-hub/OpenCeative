//! 会话分叉端口：工作区准备器与服务契约。

use std::future::Future;
use std::pin::Pin;

use oc_protocol::{Session, SessionForkParams};

use super::error::ForkError;
use super::types::{ForkWorkspacePlan, ProvisionedWorkspace};

/// 会话分叉异步结果类型。
pub type ForkFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 新 worktree 工作区准备端口。
pub trait ForkWorkspaceProvisioner: Send + Sync {
    /// 准备隔离 worktree；失败不得留下半创建目录/分支。
    fn provision(
        &self,
        plan: &ForkWorkspacePlan,
    ) -> ForkFuture<'_, Result<ProvisionedWorkspace, ForkError>>;
    /// DB 事务失败后的补偿清理。
    fn compensate(
        &self,
        provisioned: &ProvisionedWorkspace,
    ) -> ForkFuture<'_, Result<(), ForkError>>;
}

/// 会话分叉应用服务端口。
pub trait SessionForkService: Send + Sync {
    /// 按协议参数创建分叉会话。
    fn fork(&self, params: SessionForkParams) -> ForkFuture<'_, Result<Session, ForkError>>;
}
