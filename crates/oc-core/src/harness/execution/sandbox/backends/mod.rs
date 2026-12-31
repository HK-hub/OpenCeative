//! 内置沙箱后端集合。

mod bubblewrap;
mod container;
mod firejail;
mod gvisor;
mod helper;
mod kata;
mod landlock;
mod sandbox_exec;
mod windows;

pub use bubblewrap::BubblewrapBackend;
pub use container::{ContainerBackend, ContainerRuntime};
pub use firejail::FirejailBackend;
pub use gvisor::{DEFAULT_GVISOR_RUNTIME, GvisorBackend};
pub use kata::{DEFAULT_KATA_RUNTIME, KataBackend};
pub use landlock::LandlockBackend;
pub use sandbox_exec::SandboxExecBackend;
pub use windows::{WindowsAppContainerBackend, WindowsJobBackend};
