//! 提示词输入解析端口。

use super::error::PromptInputError;
use super::types::{PromptInputRequest, ResolvedPromptInput};

/// 提示词输入解析与材料化端口。
///
/// 实现必须无共享可变状态、可并发调用；允许同步 IO（由驱动在
/// `spawn_blocking` 中调用），但不得访问网络或执行外部命令。
pub trait PromptInputResolver: Send + Sync {
    /// 解析并材料化一次用户输入。
    fn resolve(&self, request: PromptInputRequest)
    -> Result<ResolvedPromptInput, PromptInputError>;
}
