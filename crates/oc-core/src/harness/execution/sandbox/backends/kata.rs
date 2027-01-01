//! Kata Containers 后端：docker + Kata microVM OCI runtime（默认 `kata-runtime`）。

use crate::harness::execution::types::{ExecutionEnvironmentError, ExecutionRequest};

use super::super::ports::SandboxBackend;
use super::super::types::{SandboxBackendId, SandboxCapabilities, SandboxPolicy};
use super::container::build_run_args;

/// 未配置时使用的默认 Kata runtime 名。
pub const DEFAULT_KATA_RUNTIME: &str = "kata-runtime";
const KATA_HOST_BINARY: &str = "docker";
const KATA_GUEST_AGENT_TARGET: &str = "/opt/opencreative/oc-guest-agent";
const ENV_GUEST_AGENT: &str = "OC_GUEST_AGENT";
const ENV_EGRESS_ALLOW: &str = "OC_MICROVM_EGRESS_ALLOW";
const ENV_HTTPS_PROXY: &str = "HTTPS_PROXY";
const ENV_HTTP_PROXY: &str = "HTTP_PROXY";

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
        let mut args = build_run_args(&request, policy, Some(runtime))?;
        append_guest_agent(&mut args, policy)?;
        append_egress_policy(&mut args, policy);
        Ok(ExecutionRequest {
            program: KATA_HOST_BINARY.to_owned(),
            args,
            ..request
        })
    }
}

fn append_guest_agent(
    args: &mut Vec<String>,
    policy: &SandboxPolicy,
) -> Result<(), ExecutionEnvironmentError> {
    let Some(path) = &policy.microvm_guest_agent_path else {
        return Ok(());
    };
    if !path.is_file() {
        return Err(ExecutionEnvironmentError::Unavailable(format!(
            "microVM guest agent 资产不存在：{}",
            path.display()
        )));
    }
    let host = path.to_string_lossy().into_owned();
    args.push("-v".to_owned());
    args.push(format!("{host}:{KATA_GUEST_AGENT_TARGET}:ro"));
    args.push("--env".to_owned());
    args.push(format!("{ENV_GUEST_AGENT}={KATA_GUEST_AGENT_TARGET}"));
    Ok(())
}

fn append_egress_policy(args: &mut Vec<String>, policy: &SandboxPolicy) {
    if let Some(proxy) = &policy.microvm_egress_proxy {
        for key in [ENV_HTTPS_PROXY, ENV_HTTP_PROXY] {
            args.push("--env".to_owned());
            args.push(format!("{key}={proxy}"));
        }
        args.push("--env".to_owned());
        args.push("NO_PROXY=localhost,127.0.0.1".to_owned());
    }
    if !policy.microvm_egress_allowlist.is_empty() {
        args.push("--env".to_owned());
        args.push(format!(
            "{ENV_EGRESS_ALLOW}={}",
            policy.microvm_egress_allowlist.join(",")
        ));
    }
}
