//! Linux bubblewrap 后端：namespace + bind mount 实现文件系统与网络隔离。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};

const BWRAP_BINARY: &str = "bwrap";
const ROOT: &str = "/";
const TMP_DIR: &str = "/tmp";
const DEV_DIR: &str = "/dev";
const PROC_DIR: &str = "/proc";

/// bubblewrap 后端。
#[derive(Debug, Default)]
pub struct BubblewrapBackend;

impl SandboxBackend for BubblewrapBackend {
    fn id(&self) -> SandboxBackendId {
        SandboxBackendId::Bubblewrap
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
        let cwd = request.cwd.to_string_lossy().into_owned();
        let mut args: Vec<String> = vec![
            "--die-with-parent".to_owned(),
            "--unshare-pid".to_owned(),
            "--unshare-ipc".to_owned(),
            "--unshare-uts".to_owned(),
            "--dev".to_owned(),
            DEV_DIR.to_owned(),
            "--proc".to_owned(),
            PROC_DIR.to_owned(),
        ];
        match policy.filesystem {
            SandboxFilesystem::ReadOnly => {
                push_pair(&mut args, "--ro-bind", ROOT, ROOT);
                push_pair(&mut args, "--tmpfs", TMP_DIR, "");
            }
            SandboxFilesystem::WorkspaceWrite => {
                push_pair(&mut args, "--ro-bind", ROOT, ROOT);
                push_pair(&mut args, "--bind", &cwd, &cwd);
                push_pair(&mut args, "--tmpfs", TMP_DIR, "");
            }
            SandboxFilesystem::FullAccess => {
                push_pair(&mut args, "--bind", ROOT, ROOT);
            }
        }
        for path in &policy.extra_writable_paths {
            let value = path.to_string_lossy().into_owned();
            push_pair(&mut args, "--bind", &value, &value);
        }
        if policy.network == SandboxNetwork::Deny {
            args.push("--unshare-net".to_owned());
        }
        push_pair(&mut args, "--chdir", &cwd, "");
        args.push("--".to_owned());
        args.push(request.program);
        args.extend(request.args);
        Ok(ExecutionRequest {
            program: BWRAP_BINARY.to_owned(),
            args,
            ..request
        })
    }
}

fn push_pair(args: &mut Vec<String>, flag: &str, first: &str, second: &str) {
    args.push(flag.to_owned());
    args.push(first.to_owned());
    if !second.is_empty() {
        args.push(second.to_owned());
    }
}
