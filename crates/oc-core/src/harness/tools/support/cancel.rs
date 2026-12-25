//! 取消信号检查辅助。

use tokio::sync::watch;

use super::super::contract::ToolError;

pub(crate) fn check_cancelled(cancel: &watch::Receiver<bool>) -> Result<(), ToolError> {
    if *cancel.borrow() {
        Err(ToolError::Cancelled)
    } else {
        Ok(())
    }
}
