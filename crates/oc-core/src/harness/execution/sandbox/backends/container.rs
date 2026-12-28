//! 容器后端：docker / podman 共用同一套 `run` 参数构造。

use crate::harness::execution::types::{
    ExecutionEnvironmentError, ExecutionMode, ExecutionRequest,
};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};

const NETWORK_NONE: &str = "none";
const NETWORK_BRIDGE: &str = "bridge";
const MISSING_IMAGE: &str =
    "容器沙箱需要配置 execution.sandbox.container_image（例如 debian:stable-slim）";

/// 容器后端种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContainerRuntime {
    /// Docker。
    Docker,
    /// Podman。
    Podman,
}

impl ContainerRuntime {
    fn id(self) -> SandboxBackendId {
        match self {
            Self::Docker => SandboxBackendId::Docker,
            Self::Podman => SandboxBackendId::Podman,
        }
    }
}

/// 容器沙箱后端。
#[derive(Debug)]
pub struct ContainerBackend {
    runtime: ContainerRuntime,
}

impl ContainerBackend {
    /// 以指定运行时创建后端。
    pub fn new(runtime: ContainerRuntime) -> Self {
        Self { runtime }
    }
}

impl SandboxBackend for ContainerBackend {
    fn id(&self) -> SandboxBackendId {
        self.runtime.id()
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
        let args = build_run_args(&request, policy, None)?;
        Ok(ExecutionRequest {
            program: self.runtime.id().binary_name().to_owned(),
            args,
            ..request
        })
    }
}

/// 构造容器 `run` 参数；`runtime_class` 非空时追加 `--runtime`。
pub(super) fn build_run_args(
    request: &ExecutionRequest,
    policy: &SandboxPolicy,
    runtime_class: Option<&str>,
) -> Result<Vec<String>, ExecutionEnvironmentError> {
    let image = policy
        .container_image
        .clone()
        .ok_or_else(|| ExecutionEnvironmentError::Unavailable(MISSING_IMAGE.to_owned()))?;
    let cwd = request.cwd.to_string_lossy().into_owned();
    let mut args = vec![
        "run".to_owned(),
        "--rm".to_owned(),
        "-i".to_owned(),
        "-w".to_owned(),
        cwd.clone(),
    ];
    if matches!(request.mode, ExecutionMode::Pty(_)) {
        args.push("-t".to_owned());
    }
    if let Some(runtime) = runtime_class {
        args.push(format!("--runtime={runtime}"));
    }
    args.push("--network".to_owned());
    args.push(
        match policy.network {
            SandboxNetwork::Deny => NETWORK_NONE,
            SandboxNetwork::Allow => NETWORK_BRIDGE,
        }
        .to_owned(),
    );
    match policy.filesystem {
        SandboxFilesystem::ReadOnly => {
            args.push("--read-only".to_owned());
            args.push("-v".to_owned());
            args.push(format!("{cwd}:{cwd}:ro"));
        }
        SandboxFilesystem::WorkspaceWrite => {
            args.push("-v".to_owned());
            args.push(format!("{cwd}:{cwd}"));
        }
        SandboxFilesystem::FullAccess => {}
    }
    for path in &policy.extra_writable_paths {
        let value = path.to_string_lossy().into_owned();
        args.push("-v".to_owned());
        args.push(format!("{value}:{value}"));
    }
    args.push("--entrypoint".to_owned());
    args.push(request.program.clone());
    args.push(image);
    args.extend(request.args.clone());
    Ok(args)
}
