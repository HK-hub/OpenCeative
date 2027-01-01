//! Sidecar 监督器端口。

use serde_json::Value;

use super::types::{SidecarError, SidecarFuture, SidecarStatus};

/// Sidecar 进程监督端口：启动、请求/响应、关闭与状态快照。
pub trait SidecarSupervisor: Send + Sync {
    /// 启动子进程并完成 `initialize` 握手；已运行则返回当前状态。
    fn start(&self) -> SidecarFuture<'_, Result<SidecarStatus, SidecarError>>;
    /// 发送 JSON-RPC 请求并按 id 关联响应；失败时按策略重试重启。
    fn request(
        &self,
        method: &str,
        params: Value,
    ) -> SidecarFuture<'_, Result<Value, SidecarError>>;
    /// 优雅关闭：发送 `shutdown`、关闭 stdin、等待宽限后强制终止。
    fn shutdown(&self) -> SidecarFuture<'_, Result<(), SidecarError>>;
    /// 返回当前状态快照。
    fn status(&self) -> SidecarStatus;
}
