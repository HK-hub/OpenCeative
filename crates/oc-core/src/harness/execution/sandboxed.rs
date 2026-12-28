//! 沙箱执行环境：策略 + 后端决定实际隔离，启动复用真实环境。

use std::sync::Arc;

use super::environment::ExecutionEnvironment;
use super::handle::ExecutionHandle;
use super::native::NativeExecutionEnvironment;
use super::sandbox::{SandboxBackend, SandboxBackendId, SandboxCapabilities, SandboxPolicy};
use super::streaming::StreamingProcess;
use super::types::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironmentError, ExecutionEnvironmentKind,
    ExecutionFuture, ExecutionRequest, PreparedExecution,
};

const SANDBOX_UNAVAILABLE_REASON: &str = "沙箱执行后端尚未配置";

/// 沙箱执行环境。
pub struct SandboxedExecutionEnvironment {
    backend: Option<Arc<dyn SandboxBackend>>,
    policy: SandboxPolicy,
    native: NativeExecutionEnvironment,
}

impl Default for SandboxedExecutionEnvironment {
    fn default() -> Self {
        Self {
            backend: None,
            policy: SandboxPolicy::default(),
            native: NativeExecutionEnvironment,
        }
    }
}

impl SandboxedExecutionEnvironment {
    /// 使用后端与策略创建沙箱环境。
    pub fn new(
        backend: Arc<dyn SandboxBackend>,
        policy: SandboxPolicy,
    ) -> Result<Self, ExecutionEnvironmentError> {
        policy.validate()?;
        Ok(Self {
            backend: Some(backend),
            policy,
            native: NativeExecutionEnvironment,
        })
    }

    /// 后端标识；未配置时为 `None`。
    pub fn backend_id(&self) -> Option<SandboxBackendId> {
        self.backend.as_ref().map(|backend| backend.id())
    }

    /// 当前策略。
    pub fn policy(&self) -> &SandboxPolicy {
        &self.policy
    }

    fn backend_capabilities(&self) -> Option<SandboxCapabilities> {
        self.backend.as_ref().map(|backend| backend.capabilities())
    }
}

impl ExecutionEnvironment for SandboxedExecutionEnvironment {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Sandboxed
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        let isolation = self.backend_capabilities();
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Sandboxed,
            available: isolation.is_some(),
            process_isolation: isolation.is_some_and(|caps| caps.process_isolation),
            filesystem_isolation: isolation.is_some_and(|caps| caps.filesystem_isolation),
            network_isolation: isolation.is_some_and(|caps| caps.network_isolation),
            pty_supported: isolation.is_some() && super::pty::is_supported(),
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        match self.backend {
            Some(_) => self.policy.validate(),
            None => Err(ExecutionEnvironmentError::Unavailable(
                SANDBOX_UNAVAILABLE_REASON.to_owned(),
            )),
        }
    }

    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        self.check_available()?;
        let backend = self.backend.as_ref().ok_or_else(|| {
            ExecutionEnvironmentError::Unavailable(SANDBOX_UNAVAILABLE_REASON.to_owned())
        })?;
        let prepared = self.native.prepare(request)?;
        let wrapped = backend.wrap(prepared.request, &self.policy)?;
        self.native.prepare(wrapped)
    }

    fn spawn(
        &self,
        prepared: PreparedExecution,
        cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        self.native.spawn(prepared, cancel)
    }

    fn spawn_streaming(
        &self,
        prepared: PreparedExecution,
    ) -> ExecutionFuture<'_, Result<StreamingProcess, ExecutionEnvironmentError>> {
        self.native.spawn_streaming(prepared)
    }
}
