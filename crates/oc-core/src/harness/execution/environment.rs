//! 执行环境端口。

use super::handle::ExecutionHandle;
use super::streaming::StreamingProcess;
use super::types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionRequest, PreparedExecution,
};

/// 执行环境端口。
pub trait ExecutionEnvironment: Send + Sync {
    /// 环境种类。
    fn kind(&self) -> ExecutionEnvironmentKind;
    /// 环境能力。
    fn capabilities(&self) -> ExecutionCapabilities;
    /// 检查环境当前是否可用且满足必需能力。
    fn check_available(&self) -> Result<(), ExecutionEnvironmentError>;
    /// 校验并准备执行请求。
    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError>;
    /// 启动进程并返回执行句柄。
    fn spawn(
        &self,
        prepared: PreparedExecution,
        cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>>;
    /// 以流式方式启动进程（后台任务等非阻塞场景）。
    ///
    /// 仅支持 pipe 模式：不设执行超时、不缓冲全量输出，由调用方接管输出读取并
    /// 通过 [`StreamingProcess`] 等待或终止进程。沙箱环境必须在同一策略下启动，
    /// 不得绕过隔离直接 spawn 宿主进程。
    fn spawn_streaming(
        &self,
        prepared: PreparedExecution,
    ) -> ExecutionFuture<'_, Result<StreamingProcess, ExecutionEnvironmentError>>;
}
