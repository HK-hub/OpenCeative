//! Linux firejail 后端：全局只读根 + 网络开关 + 工作区可写（粗粒度）。
//!
//! firejail 的 profile 语义与 bubblewrap 不同：这里只使用文档稳定的开关，
//! 因此文件系统隔离是「根只读 + 指定目录可写」的粗粒度近似。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};

const FIREJAIL_BINARY: &str = "firejail";
const ROOT: &str = "/";

/// firejail 后端。
#[derive(Debug, Default)]
pub struct FirejailBackend;

impl SandboxBackend for FirejailBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::Firejail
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
        let mut args = vec![
            "--quiet".to_owned(),
            "--noprofile".to_owned(),
            "--private-tmp".to_owned(),
        ];
        if policy.network == SandboxNetwork::Deny {
            args.push("--net=none".to_owned());
        }
        match policy.filesystem {
            SandboxFilesystem::ReadOnly => args.push(format!("--read-only={ROOT}")),
            SandboxFilesystem::WorkspaceWrite => {
                args.push(format!("--read-only={ROOT}"));
                args.push(format!("--read-write={}", request.cwd.to_string_lossy()));
            }
            SandboxFilesystem::FullAccess => {}
        }
        for path in &policy.extra_writable_paths {
            args.push(format!("--read-write={}", path.to_string_lossy()));
        }
        args.push("--".to_owned());
        args.push(request.program);
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: FIREJAIL_BINARY.to_owned(),
            args,
            ..request
        })
    }
}
