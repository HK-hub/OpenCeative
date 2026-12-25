//! 压缩记录与消息切片的索引计算。

use oc_protocol::{Compaction, MessageNode};

/// 计算最新压缩记录的保留起点索引。
pub(crate) fn compaction_start_index(
    messages: &[MessageNode],
    compaction: Option<&Compaction>,
) -> usize {
    let Some(compaction) = compaction else {
        return 0;
    };
    let Some(first_kept_id) = compaction.first_kept_message_id.as_deref() else {
        return messages.len();
    };
    messages
        .iter()
        .position(|message| message.id == first_kept_id)
        .unwrap_or(0)
}
