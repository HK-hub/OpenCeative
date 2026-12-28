//! gVisor 后端：docker + `runsc` 运行时（用户态内核）。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{SandboxBackendId, SandboxCapabilities, SandboxPolicy};
use super::container::build_run_args;

/// 未配置时使用的默认 gVisor 运行时名。
pub const DEFAULT_GVISOR_RUNTIME: &str = "runsc";
const GVISOR_HOST_BINARY: &str = "docker";

/// gVisor 后端。
#[derive(Debug, Default)]
pub struct GvisorBackend;

impl SandboxBackend for GvisorBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::Gvisor
    }

    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            process_isolation: true,
            filesystem_isolation: true,
            network_isolation: true,
        }
    }

    fn wrap(
        &self,
        request: ExecutionRequest,
        policy: &SandboxPolicy,
    ) -> Result<ExecutionRequest, ExecutionEnvironmentError> {
        policy.validate()?;
        let runtime = policy
            .container_runtime
            .as_deref()
            .unwrap_or(DEFAULT_GVISOR_RUNTIME);
        let args = build_run_args(&request, policy, Some(runtime))?;
        Ok(ExecutionRequest {
            program: GVISOR_HOST_BINARY.to_owned(),
            args,
            ..request
        })
    }
}
