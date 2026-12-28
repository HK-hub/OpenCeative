//! Linux 内核沙箱后端：助手应用 Landlock（文件系统）+ seccomp（网络/高危 syscall）后 exec。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};
use super::helper;

const HELPER_SUBCOMMAND: &str = "linux";
const FLAG_WRITE: &str = "--write";
const FLAG_NETWORK: &str = "--network";
const NETWORK_DENY: &str = "deny";
const NETWORK_ALLOW: &str = "allow";
const SEPARATOR: &str = "--";

/// Landlock 后端。
#[derive(Debug, Default)]
pub struct LandlockBackend;

impl SandboxBackend for LandlockBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::Landlock
    }

    /// 文件系统由 Landlock 限制；网络由 seccomp 阻断网络 syscall（`deny` 档位）。
    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            process_isolation: false,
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
        let helper = helper::resolve(policy.helper_path.as_ref())?;
        let mut args = vec![HELPER_SUBCOMMAND.to_owned()];
        if policy.filesystem != SandboxFilesystem::ReadOnly {
            args.push(FLAG_WRITE.to_owned());
            args.push(request.cwd.to_string_lossy().into_owned());
        }
        if policy.filesystem != SandboxFilesystem::FullAccess {
            for path in &policy.extra_writable_paths {
                args.push(FLAG_WRITE.to_owned());
                args.push(path.to_string_lossy().into_owned());
            }
        }
        args.push(FLAG_NETWORK.to_owned());
        args.push(
            match policy.network {
                SandboxNetwork::Deny => NETWORK_DENY,
                SandboxNetwork::Allow => NETWORK_ALLOW,
            }
            .to_owned(),
        );
        args.push(SEPARATOR.to_owned());
        args.push(request.program);
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: helper.to_string_lossy().into_owned(),
            args,
            ..request
        })
    }
}
