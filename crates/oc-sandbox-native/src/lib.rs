//! 沙箱助手库：解析助手参数，并在目标进程内应用平台沙箱原语。
//!
//! 本 crate 是 ADR-0004 批准的唯一沙箱原生适配点。当前实现（Landlock）不需要
//! `unsafe`，因此仍保持 `#![forbid(unsafe_code)]`；后续 seccomp/AppContainer/
//! microVM FFI 若必须 `unsafe`，只能在此 crate 内、按平台 `cfg` 门控并附
//! `// SAFETY:` 证明。
//!
//! 关键不变量：助手必须先完成沙箱限制，再 `exec` 目标程序；任何一步失败都
//! 以非零退出码终止，绝不在未受限状态下执行目标命令。

#![forbid(unsafe_code)]

pub mod args;

#[cfg(target_os = "linux")]
pub mod landlock_apply;

#[cfg(target_os = "linux")]
pub mod seccomp_apply;
