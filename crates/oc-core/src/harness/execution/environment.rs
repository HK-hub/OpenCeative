//! 执行环境端口。

use super::handle::ExecutionHandle;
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
}
