//! Windows 沙箱原语：Job Object 进程树收敛与 AppContainer 低权限容器。
//!
//! 本模块是 ADR-0004 授权的 `unsafe` 边界：所有 FFI 调用都集中在这里，
//! 每个 `unsafe` 块都说明调用前置条件与句柄生命周期。

pub mod appcontainer;
pub mod job;
mod profile_lock;
