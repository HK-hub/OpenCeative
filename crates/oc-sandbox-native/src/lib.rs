//! 沙箱助手库：解析助手参数，并在目标进程内应用平台沙箱原语。
//!
//! 本 crate 是 ADR-0004 批准的唯一沙箱原生适配点。crate 级 `deny(unsafe_code)`
//! 保持默认禁止，只有 `windows` 模块显式 `#[allow(unsafe_code)]`（Windows FFI
//! 无法避免），且每处 `unsafe` 都必须附 `// SAFETY:` 证明与平台 `cfg` 门控。
//!
//! 关键不变量：助手必须先完成沙箱限制，再 `exec` 目标程序；任何一步失败都
//! 以非零退出码终止，绝不在未受限状态下执行目标命令。

#![deny(unsafe_code)]

pub mod args;

#[cfg(target_os = "linux")]
pub mod landlock_apply;

#[cfg(target_os = "linux")]
pub mod seccomp_apply;

#[cfg(windows)]
#[allow(unsafe_code)]
pub mod windows;
