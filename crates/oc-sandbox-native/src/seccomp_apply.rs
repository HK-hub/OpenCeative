//! Linux seccomp-bpf：默认放行，按需拒绝网络与高危 syscall。
//!
//! 采用 `seccompiler`（rust-vmm）构建并安装过滤器：匹配规则命中时返回 `EPERM`，
//! 未命中则放行。这样既阻断联网能力，又不会让正常构建工具因未知 syscall 崩溃。

use std::collections::BTreeMap;

use seccompiler::{
    BpfProgram, SeccompAction, SeccompFilter, SeccompRule, TargetArch, apply_filter,
};

/// seccomp 安装失败。
#[derive(Debug, thiserror::Error)]
pub enum SeccompError {
    /// 过滤器构建失败。
    #[error("seccomp 过滤器构建失败：{0}")]
    Build(String),
    /// 过滤器安装失败。
    #[error("seccomp 过滤器安装失败：{0}")]
    Install(String),
}

/// 安装 syscall 过滤器；`deny_network` 为真时同时阻断网络 syscall。
pub fn apply(deny_network: bool) -> Result<(), SeccompError> {
    let mut rules: BTreeMap<i64, Vec<SeccompRule>> = BTreeMap::new();
    for syscall in DANGEROUS_SYSCALLS {
        rules.insert(*syscall, vec![SeccompRule::new(Vec::new()).map_err(build)?]);
    }
    if deny_network {
        for syscall in NETWORK_SYSCALLS {
            rules.insert(*syscall, vec![SeccompRule::new(Vec::new()).map_err(build)?]);
        }
    }
    let filter = SeccompFilter::new(
        rules,
        SeccompAction::Allow,
        SeccompAction::Errno(libc::EPERM as u32),
        target_arch()?,
    )
    .map_err(build)?;
    let program: BpfProgram = filter.try_into().map_err(build)?;
    apply_filter(&program).map_err(|error| SeccompError::Install(error.to_string()))
}

fn build(error: impl std::fmt::Display) -> SeccompError {
    SeccompError::Build(error.to_string())
}

/// 无论如何都拒绝的高危 syscall。
const DANGEROUS_SYSCALLS: &[i64] = &[
    libc::SYS_ptrace,
    libc::SYS_mount,
    libc::SYS_umount2,
    libc::SYS_kexec_load,
    libc::SYS_kexec_file_load,
    libc::SYS_reboot,
    libc::SYS_bpf,
    libc::SYS_init_module,
    libc::SYS_finit_module,
    libc::SYS_delete_module,
    libc::SYS_swapon,
    libc::SYS_swapoff,
    libc::SYS_acct,
];

/// 网络相关 syscall；仅在 `deny` 档位启用。
const NETWORK_SYSCALLS: &[i64] = &[
    libc::SYS_socket,
    libc::SYS_socketpair,
    libc::SYS_connect,
    libc::SYS_bind,
    libc::SYS_listen,
    libc::SYS_accept,
    libc::SYS_accept4,
    libc::SYS_sendto,
    libc::SYS_recvfrom,
    libc::SYS_sendmsg,
    libc::SYS_recvmsg,
    libc::SYS_shutdown,
    libc::SYS_getsockopt,
    libc::SYS_setsockopt,
    libc::SYS_getpeername,
    libc::SYS_getsockname,
];

fn target_arch() -> Result<TargetArch, SeccompError> {
    #[cfg(target_arch = "x86_64")]
    {
        Ok(TargetArch::x86_64)
    }
    #[cfg(target_arch = "aarch64")]
    {
        Ok(TargetArch::aarch64)
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        Err(SeccompError::Build(
            "当前架构不支持 seccomp 后端（仅 x86_64/aarch64）".to_owned(),
        ))
    }
}
