//! 沙箱后端标识、隔离档位与策略值对象。

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::harness::execution::types::ExecutionEnvironmentError;

const BACKEND_AUTO: &str = "auto";
const NETWORK_DENY: &str = "deny";
const NETWORK_ALLOW: &str = "allow";
const FS_READ_ONLY: &str = "read_only";
const FS_WORKSPACE_WRITE: &str = "workspace_write";
const FS_FULL_ACCESS: &str = "full_access";

/// 内置沙箱后端标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxBackendId {
    /// Linux：bubblewrap（namespace + bind mount）。
    Bubblewrap,
    /// Linux：firejail（受限 profile + 网络开关）。
    Firejail,
    /// Linux：Landlock（助手进程应用内核规则后 exec）。
    Landlock,
    /// macOS：sandbox-exec（Seatbelt SBPL）。
    SandboxExec,
    /// 跨平台：docker run。
    Docker,
    /// 跨平台：podman run。
    Podman,
    /// 跨平台：docker + gVisor（runsc）运行时。
    Gvisor,
    /// 跨平台：docker + Kata Containers microVM 运行时。
    Kata,
    /// Windows：Job Object 进程树收敛。
    WindowsJob,
    /// Windows：AppContainer 低权限容器。
    WindowsAppContainer,
}

impl SandboxBackendId {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Bubblewrap => "bubblewrap",
            Self::Firejail => "firejail",
            Self::Landlock => "landlock",
            Self::SandboxExec => "sandbox_exec",
            Self::Docker => "docker",
            Self::Podman => "podman",
            Self::Gvisor => "gvisor",
            Self::Kata => "kata",
            Self::WindowsJob => "windows_job",
            Self::WindowsAppContainer => "windows_appcontainer",
        }
    }

    /// 解析后端配置值；`auto` 返回 `None`。
    pub fn parse(raw: &str) -> Option<Option<Self>> {
        if raw == BACKEND_AUTO {
            return Some(None);
        }
        Some(match raw {
            "bubblewrap" => Some(Self::Bubblewrap),
            "firejail" => Some(Self::Firejail),
            "landlock" => Some(Self::Landlock),
            "sandbox_exec" => Some(Self::SandboxExec),
            "docker" => Some(Self::Docker),
            "podman" => Some(Self::Podman),
            "gvisor" => Some(Self::Gvisor),
            "kata" => Some(Self::Kata),
            "windows_job" => Some(Self::WindowsJob),
            "windows_appcontainer" => Some(Self::WindowsAppContainer),
            _ => return None,
        })
    }

    /// 该后端是否可能在当前操作系统上运行。
    pub fn supported_on_current_platform(self) -> bool {
        match self {
            Self::Bubblewrap | Self::Firejail | Self::Landlock => cfg!(target_os = "linux"),
            Self::SandboxExec => cfg!(target_os = "macos"),
            Self::Docker | Self::Podman | Self::Gvisor | Self::Kata => true,
            Self::WindowsJob | Self::WindowsAppContainer => cfg!(windows),
        }
    }

    /// 后端依赖的可执行文件名。
    pub fn binary_name(self) -> &'static str {
        match self {
            Self::Bubblewrap => "bwrap",
            Self::Firejail => "firejail",
            Self::Landlock => "oc-sandbox-helper",
            Self::SandboxExec => "sandbox-exec",
            Self::Docker => "docker",
            Self::Podman => "podman",
            Self::Gvisor | Self::Kata => "docker",
            Self::WindowsJob | Self::WindowsAppContainer => "oc-sandbox-helper",
        }
    }
}

/// 网络隔离档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxNetwork {
    /// 禁止沙箱内进程访问网络（默认）。
    Deny,
    /// 允许网络访问。
    Allow,
}

impl SandboxNetwork {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deny => NETWORK_DENY,
            Self::Allow => NETWORK_ALLOW,
        }
    }

    /// 解析配置值。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            NETWORK_DENY => Some(Self::Deny),
            NETWORK_ALLOW => Some(Self::Allow),
            _ => None,
        }
    }
}

/// 文件系统隔离档位。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxFilesystem {
    /// 只读根文件系统。
    ReadOnly,
    /// 根只读 + 工作区可写（默认）。
    WorkspaceWrite,
    /// 不做文件系统限制。
    FullAccess,
}

impl SandboxFilesystem {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReadOnly => FS_READ_ONLY,
            Self::WorkspaceWrite => FS_WORKSPACE_WRITE,
            Self::FullAccess => FS_FULL_ACCESS,
        }
    }

    /// 解析配置值。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            FS_READ_ONLY => Some(Self::ReadOnly),
            FS_WORKSPACE_WRITE => Some(Self::WorkspaceWrite),
            FS_FULL_ACCESS => Some(Self::FullAccess),
            _ => None,
        }
    }
}

/// 一次沙箱执行使用的策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    /// 文件系统档位。
    pub filesystem: SandboxFilesystem,
    /// 网络档位。
    pub network: SandboxNetwork,
    /// 额外可写根（必须绝对路径）。
    pub extra_writable_paths: Vec<PathBuf>,
    /// 容器后端使用的镜像；为空时容器后端不可用。
    pub container_image: Option<String>,
    /// 容器运行时类（如 gVisor 的 `runsc`）；为空表示默认运行时。
    pub container_runtime: Option<String>,
    /// 原生助手可执行文件路径；为空表示使用当前可执行文件同目录的助手。
    pub helper_path: Option<PathBuf>,
    /// microVM/Kata 出口代理白名单（主机名或 IP）；非空时要求网络档位为 `Allow`。
    pub microvm_egress_allowlist: Vec<String>,
    /// microVM/Kata 出口 HTTP(S) 代理 URL。
    pub microvm_egress_proxy: Option<String>,
    /// microVM/Kata guest agent 可执行文件路径（只读挂载进 guest）。
    pub microvm_guest_agent_path: Option<PathBuf>,
}

impl Default for SandboxPolicy {
    fn default() -> Self {
        Self {
            filesystem: SandboxFilesystem::WorkspaceWrite,
            network: SandboxNetwork::Deny,
            extra_writable_paths: Vec::new(),
            container_image: None,
            container_runtime: None,
            helper_path: None,
            microvm_egress_allowlist: Vec::new(),
            microvm_egress_proxy: None,
            microvm_guest_agent_path: None,
        }
    }
}

impl SandboxPolicy {
    /// 校验策略：附加可写根必须绝对、无 NUL 且去重。
    pub fn validate(&self) -> Result<(), ExecutionEnvironmentError> {
        let mut seen = std::collections::BTreeSet::new();
        for path in &self.extra_writable_paths {
            if !path.is_absolute() {
                return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                    "沙箱附加可写路径必须是绝对路径：{}",
                    path.display()
                )));
            }
            if path.to_string_lossy().contains('\0') {
                return Err(ExecutionEnvironmentError::InvalidRequest(
                    "沙箱附加可写路径不能包含 NUL 字符".to_owned(),
                ));
            }
            if !seen.insert(path.clone()) {
                return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                    "沙箱附加可写路径重复：{}",
                    path.display()
                )));
            }
        }
        if !self.microvm_egress_allowlist.is_empty() && self.network != SandboxNetwork::Allow {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "沙箱出口白名单需要 execution.sandbox.network=allow".to_owned(),
            ));
        }
        if self.microvm_egress_allowlist.len() > MAX_EGRESS_ALLOWLIST_ENTRIES {
            return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                "沙箱出口白名单最多 {MAX_EGRESS_ALLOWLIST_ENTRIES} 项"
            )));
        }
        let mut hosts = std::collections::BTreeSet::new();
        for host in &self.microvm_egress_allowlist {
            if !is_valid_egress_host(host) {
                return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                    "沙箱出口白名单项无效：{host}"
                )));
            }
            if !hosts.insert(host.as_str()) {
                return Err(ExecutionEnvironmentError::InvalidRequest(format!(
                    "沙箱出口白名单项重复：{host}"
                )));
            }
        }
        if let Some(proxy) = &self.microvm_egress_proxy
            && !(proxy.starts_with("http://") || proxy.starts_with("https://"))
        {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "沙箱出口代理必须是 http:// 或 https:// URL".to_owned(),
            ));
        }
        if let Some(path) = &self.microvm_guest_agent_path
            && (!path.is_absolute() || path.to_string_lossy().contains('\0'))
        {
            return Err(ExecutionEnvironmentError::InvalidRequest(
                "microVM guest agent 路径必须是绝对路径且不含 NUL".to_owned(),
            ));
        }
        Ok(())
    }
}

const MAX_EGRESS_ALLOWLIST_ENTRIES: usize = 64;

fn is_valid_egress_host(host: &str) -> bool {
    !host.is_empty()
        && host.len() <= 253
        && !host.contains("://")
        && !host.contains('/')
        && !host.contains('\\')
        && !host.contains('@')
        && !host.chars().any(|c| c.is_whitespace() || c.is_control())
        && host
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']'))
}

/// 后端声明的隔离能力。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SandboxCapabilities {
    /// 是否隔离进程视图（PID/命名空间或容器）。
    pub process_isolation: bool,
    /// 是否限制文件系统写入范围。
    pub filesystem_isolation: bool,
    /// 是否可禁止网络访问。
    pub network_isolation: bool,
}
