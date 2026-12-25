//! 压缩摘要片段提供者。

use crate::harness::provider::ChatMessage;

use super::super::ports::ContextFragmentProvider;
use super::super::types::ContextRequest;

const COMPACTION_SUMMARY_PRIORITY: i32 = 20;
const COMPACTION_CONTEXT_PREFIX: &str =
    "以下是对更早会话的压缩摘要，请将其视为已确认的历史上下文：\n";

/// 压缩摘要片段。
#[derive(Debug, Default)]
pub struct CompactionSummaryFragment;

impl ContextFragmentProvider for CompactionSummaryFragment {
    fn name(&self) -> &'static str {
        "compaction_summary"
    }

    fn priority(&self) -> i32 {
        COMPACTION_SUMMARY_PRIORITY
    }

    fn provide(&self, request: &ContextRequest<'_>) -> Vec<ChatMessage> {
        request
            .compaction
            .map(|compaction| {
                vec![ChatMessage::system(format!(
                    "{COMPACTION_CONTEXT_PREFIX}{}",
                    compaction.summary
                ))]
            })
            .unwrap_or_default()
    }
}
