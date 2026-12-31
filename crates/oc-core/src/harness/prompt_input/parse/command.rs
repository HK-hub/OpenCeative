//! 起始斜杠命令识别（rig 规则：仅首词为合法命令名且不含额外路径分隔符）。

use super::super::constants::{COMMAND_PREFIX, is_command_name_continue, is_command_name_start};
use super::types::CommandInvocation;

/// 尝试把文本开头解析为斜杠命令。
///
/// `/ `、`//`、`/etc/hosts` 等返回 `None`，按普通文本处理。
pub(crate) fn parse_command(text: &str) -> Option<CommandInvocation> {
    let trimmed = text.trim_start();
    let rest = trimmed.strip_prefix(COMMAND_PREFIX)?;
    let first = rest.as_bytes().first().copied()?;
    if !is_command_name_start(first) {
        return None;
    }
    let token_end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let token = &rest[..token_end];
    if !token.bytes().skip(1).all(is_command_name_continue) {
        return None;
    }
    let args = rest[token_end..].trim().to_owned();
    Some(CommandInvocation {
        name: token.to_owned(),
        args,
    })
}
