//! 压缩切点选择策略与默认实现。

use oc_protocol::{MessageNode, MessageRole};

use crate::harness::context::TokenEstimator;

/// 切点选择策略端口。
pub trait CutPointSelector: Send + Sync {
    /// 返回需要保留的最近消息起始索引（`messages[..cut]` 被压缩）。
    fn select(
        &self,
        messages: &[MessageNode],
        keep_recent_tokens: u64,
        estimator: &dyn TokenEstimator,
    ) -> usize;
}

/// 默认切点策略：从最近向前保留 token 预算内的消息，并避免切断工具对。
#[derive(Debug, Default, Clone, Copy)]
pub struct RecentTokenCutPointSelector;

impl CutPointSelector for RecentTokenCutPointSelector {
    fn select(
        &self,
        messages: &[MessageNode],
        keep_recent_tokens: u64,
        estimator: &dyn TokenEstimator,
    ) -> usize {
        if messages.is_empty() {
            return 0;
        }
        let mut kept_tokens = 0u64;
        let mut cut_index = messages.len();
        for (index, message) in messages.iter().enumerate().rev() {
            let tokens = estimator.estimate_message(message);
            if kept_tokens > 0 && kept_tokens.saturating_add(tokens) > keep_recent_tokens {
                break;
            }
            kept_tokens = kept_tokens.saturating_add(tokens);
            cut_index = index;
        }
        if cut_index >= messages.len() {
            cut_index = messages.len().saturating_sub(1);
        }
        // 切在工具结果上时回退到发起该批工具调用的助手消息，保留完整工具对。
        while cut_index > 0
            && matches!(
                messages.get(cut_index).map(|message| message.role),
                Some(MessageRole::Tool)
            )
        {
            cut_index -= 1;
        }
        cut_index
    }
}
