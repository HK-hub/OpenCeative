//! Linux 内核沙箱后端：助手应用 Landlock（文件系统）+ seccomp（网络/高危 syscall）后 exec。

use std::path::PathBuf;

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};

const HELPER_BINARY: &str = "oc-sandbox-helper";
const HELPER_SUBCOMMAND: &str = "linux";
const FLAG_WRITE: &str = "--write";
const FLAG_NETWORK: &str = "--network";
const NETWORK_DENY: &str = "deny";
const NETWORK_ALLOW: &str = "allow";
const SEPARATOR: &str = "--";
const MISSING_HELPER: &str = "未找到沙箱助手 oc-sandbox-helper；请将其放在可执行文件同目录，或配置 execution.sandbox.helper_path";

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
        let helper = resolve_helper(policy)?;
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

fn resolve_helper(policy: &SandboxPolicy) -> Result<PathBuf, ExecutionEnvironmentError> {
    if let Some(path) = &policy.helper_path {
        return Ok(path.clone());
    }
    let current = std::env::current_exe().map_err(|error| {
        ExecutionEnvironmentError::Unavailable(format!("{MISSING_HELPER}：{error}"))
    })?;
    let candidate = current
        .parent()
        .map(|dir| dir.join(HELPER_BINARY))
        .ok_or_else(|| ExecutionEnvironmentError::Unavailable(MISSING_HELPER.to_owned()))?;
    if candidate.is_file() {
        return Ok(candidate);
    }
    Err(ExecutionEnvironmentError::Unavailable(format!(
        "{MISSING_HELPER}（期望路径：{}）",
        candidate.display()
    )))
}
