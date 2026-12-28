//! 沙箱后端与可用性探测端口。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::types::{SandboxBackendId, SandboxCapabilities, SandboxPolicy};

/// 沙箱后端：把普通执行请求改写为「经沙箱启动」的请求。
pub trait SandboxBackend: std::fmt::Debug + Send + Sync {
    /// 后端标识。
    fn id(&self) -> SandboxBackendId;
    /// 后端能力声明。
    fn capabilities(&self) -> SandboxCapabilities;
    /// 改写执行请求；实现不得执行进程。
    fn wrap(
        &self,
        request: ExecutionRequest,
        policy: &SandboxPolicy,
    ) -> Result<ExecutionRequest, ExecutionEnvironmentError>;
}

/// 后端可用性探测：可注入替身以便测试。
pub trait SandboxProbe: Send + Sync {
    /// 判断后端依赖的可执行文件是否可用。
    fn available(&self, id: SandboxBackendId) -> bool;
}
