//! macOS Seatbelt 后端：用 `sandbox-exec` 加载内联 SBPL 策略。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};

const SANDBOX_EXEC_BINARY: &str = "sandbox-exec";
const PROFILE_FLAG: &str = "-p";

/// Seatbelt 后端。
#[derive(Debug, Default)]
pub struct SandboxExecBackend;

impl SandboxBackend for SandboxExecBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::SandboxExec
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
        let profile = build_profile(&request, policy);
        let mut args = vec![PROFILE_FLAG.to_owned(), profile, request.program];
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: SANDBOX_EXEC_BINARY.to_owned(),
            args,
            ..request
        })
    }
}

fn build_profile(request: &ExecutionRequest, policy: &SandboxPolicy) -> String {
    let mut profile = String::from("(version 1)\n(deny default)\n(allow process*)\n");
    profile.push_str("(allow sysctl-read)\n(allow file-read*)\n");
    profile.push_str("(allow file-write* (literal \"/dev/null\") (literal \"/dev/stdout\") (literal \"/dev/stderr\"))\n");
    match policy.filesystem {
        SandboxFilesystem::ReadOnly => {}
        SandboxFilesystem::WorkspaceWrite | SandboxFilesystem::FullAccess => {
            let cwd = escape(&request.cwd.to_string_lossy());
            profile.push_str(&format!("(allow file-write* (subpath \"{cwd}\"))\n"));
        }
    }
    for path in &policy.extra_writable_paths {
        let value = escape(&path.to_string_lossy());
        profile.push_str(&format!("(allow file-write* (subpath \"{value}\"))\n"));
    }
    match policy.network {
        SandboxNetwork::Deny => profile.push_str("(deny network*)\n"),
        SandboxNetwork::Allow => profile.push_str("(allow network*)\n"),
    }
    profile
}

fn escape(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}
