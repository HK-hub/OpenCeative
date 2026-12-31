//! 沙箱后端：端口、内置 CLI 后端、探测、注册表与策略值对象。
//!
//! 后端只负责把执行请求改写成「经沙箱启动」的形式，实际启动复用
//! [`crate::harness::execution::NativeExecutionEnvironment`]，因此不需要 `unsafe`。

mod backends;
mod ports;
mod probe;
mod registry;
mod types;

pub use backends::{
    BubblewrapBackend, ContainerBackend, ContainerRuntime, DEFAULT_GVISOR_RUNTIME,
    DEFAULT_KATA_RUNTIME, FirejailBackend, GvisorBackend, KataBackend, LandlockBackend,
    SandboxExecBackend, WindowsAppContainerBackend, WindowsJobBackend,
};
pub use ports::{SandboxBackend, SandboxProbe};
pub use probe::PathSandboxProbe;
pub use registry::SandboxRegistry;
pub use types::{
    SandboxBackendId, SandboxCapabilities, SandboxFilesystem, SandboxNetwork, SandboxPolicy,
};
