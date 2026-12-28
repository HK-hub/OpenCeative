//! Windows 后端：Job Object 进程树收敛与 AppContainer 低权限容器。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{SandboxBackendId, SandboxCapabilities, SandboxPolicy};
use super::helper;

const JOB_SUBCOMMAND: &str = "windows-job";
const APPCONTAINER_SUBCOMMAND: &str = "windows-appcontainer";
const FLAG_ALLOW: &str = "--allow";
const SEPARATOR: &str = "--";

/// Job Object 后端：只做进程树收敛，不做文件系统/网络隔离。
#[derive(Debug, Default)]
pub struct WindowsJobBackend;

impl SandboxBackend for WindowsJobBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::WindowsJob
    }

    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            process_isolation: true,
            filesystem_isolation: false,
            network_isolation: false,
        }
    }

    fn wrap(
        &self,
        request: ExecutionRequest,
        policy: &SandboxPolicy,
    ) -> Result<ExecutionRequest, ExecutionEnvironmentError> {
        policy.validate()?;
        let program = helper::resolve(policy.helper_path.as_ref())?;
        let mut args = vec![
            JOB_SUBCOMMAND.to_owned(),
            SEPARATOR.to_owned(),
            request.program,
        ];
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: program.to_string_lossy().into_owned(),
            args,
            ..request
        })
    }
}

/// AppContainer 后端：低权限容器，仅授予工作区与附加目录访问。
#[derive(Debug, Default)]
pub struct WindowsAppContainerBackend;

impl SandboxBackend for WindowsAppContainerBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::WindowsAppContainer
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
        let program = helper::resolve(policy.helper_path.as_ref())?;
        let mut args = vec![APPCONTAINER_SUBCOMMAND.to_owned()];
        args.push(FLAG_ALLOW.to_owned());
        args.push(request.cwd.to_string_lossy().into_owned());
        for path in &policy.extra_writable_paths {
            args.push(FLAG_ALLOW.to_owned());
            args.push(path.to_string_lossy().into_owned());
        }
        args.push(SEPARATOR.to_owned());
        args.push(request.program);
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: program.to_string_lossy().into_owned(),
            args,
            ..request
        })
    }
}
