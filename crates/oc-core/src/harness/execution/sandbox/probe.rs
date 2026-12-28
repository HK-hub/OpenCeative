//! 基于 PATH 的沙箱后端探测。

use super::ports::SandboxProbe;
use super::types::SandboxBackendId;

/// 使用 `which` crate 在当前 PATH 中查找后端可执行文件。
#[derive(Debug, Default)]
pub struct PathSandboxProbe;

impl SandboxProbe for PathSandboxProbe {
    fn available(&self, id: SandboxBackendId) -> bool {
        if !id.supported_on_current_platform() {
            return false;
        }
        which::which(id.binary_name()).is_ok()
    }
}
