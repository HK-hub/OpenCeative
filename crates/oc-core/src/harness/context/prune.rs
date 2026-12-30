//! 旧工具结果微压缩：投影前裁剪较早的超长工具结果，降低上下文占用。

use oc_protocol::{MessageNode, MessageRole};

const PRUNED_PREFIX: &str = "[较早的工具结果已裁剪：原 ";
const PRUNED_SUFFIX: &str = " 字符；如需完整内容请重新执行对应工具]";

/// 裁剪旧工具结果（原地修改副本），返回被裁剪条数。
///
/// 仅处理除最近 `keep_recent` 条工具结果之外的更早消息；内容不超过
/// `prune_chars` 的结果保持不变；`prune_chars == 0` 表示关闭裁剪。
pub fn prune_tool_results(
    messages: &mut [MessageNode],
    keep_recent: usize,
    prune_chars: usize,
) -> usize {
    if prune_chars == 0 {
        return 0;
    }
    let tool_indices: Vec<usize> = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message.role == MessageRole::Tool)
        .map(|(index, _)| index)
        .collect();
    let prune_count = tool_indices.len().saturating_sub(keep_recent);
    let mut pruned = 0;
    for index in tool_indices.into_iter().take(prune_count) {
        let message = &mut messages[index];
        let chars = message.content.chars().count();
        if chars > prune_chars {
            message.content = format!("{PRUNED_PREFIX}{chars}{PRUNED_SUFFIX}");
            pruned += 1;
        }
    }
    pruned
}
