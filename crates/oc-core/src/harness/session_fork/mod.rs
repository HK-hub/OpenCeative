//! 会话分叉完整实现：边界校验、活动链复制、配置/待办/检查点血缘与工作区隔离。

mod error;
mod planner;
mod planning;
mod ports;
mod service;
mod types;
mod validation;
mod workspace;

pub use error::ForkError;
pub use ports::{ForkFuture, ForkWorkspaceProvisioner, SessionForkService};
pub use service::{DefaultSessionForkService, SessionForkDeps};
pub use types::{ForkWorkspacePlan, ProvisionedWorkspace};
pub use workspace::GitForkWorkspaceProvisioner;
