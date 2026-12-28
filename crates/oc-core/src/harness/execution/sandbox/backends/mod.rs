//! 内置沙箱后端集合。

mod bubblewrap;
mod container;
mod firejail;
mod sandbox_exec;

pub use bubblewrap::BubblewrapBackend;
pub use container::{ContainerBackend, ContainerRuntime};
pub use firejail::FirejailBackend;
pub use sandbox_exec::SandboxExecBackend;
