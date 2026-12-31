//! Kata Containers 后端：docker + Kata microVM OCI runtime（默认 `kata-runtime`）。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{SandboxBackendId, SandboxCapabilities, SandboxPolicy};
use super::container::build_run_args;

/// 未配置时使用的默认 Kata runtime 名。
pub const DEFAULT_KATA_RUNTIME: &str = "kata-runtime";
const KATA_HOST_BINARY: &str = "docker";

/// Kata Containers microVM 后端。
#[derive(Debug, Default)]
pub struct KataBackend;

impl SandboxBackend for KataBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::Kata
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
            .unwrap_or(DEFAULT_KATA_RUNTIME);
        let args = build_run_args(&request, policy, Some(runtime))?;
        Ok(ExecutionRequest {
            program: KATA_HOST_BINARY.to_owned(),
            args,
            ..request
        })
    }
}
