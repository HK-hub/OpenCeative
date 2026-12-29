//! Outbox 投递值对象、错误与主题常量。

/// 配置变更事件主题。
pub const OUTBOX_TOPIC_CONFIG_CHANGED: &str = "config.changed";
/// 处理器错误摘要最大字符数（写入 `last_error` 前截断）。
pub const MAX_HANDLER_ERROR_CHARS: usize = 512;

/// 单次 Outbox 批处理结果计数。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboxDispatchReport {
    /// 成功投递的事件数。
    pub dispatched: usize,
    /// 失败并安排重试的事件数。
    pub retried: usize,
    /// 进入死信的事件数。
    pub dead_lettered: usize,
    /// 无匹配处理器、告警后标记已处理的事件数。
    pub ignored: usize,
}

impl OutboxDispatchReport {
    /// 本批处理的事件总数。
    pub fn processed(&self) -> usize {
        self.dispatched + self.retried + self.dead_lettered + self.ignored
    }
}

/// Outbox 处理器错误；摘要会被截断并清理控制字符，不得包含配置明文或完整载荷。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct OutboxHandlerError {
    message: String,
}

impl OutboxHandlerError {
    /// 使用错误摘要创建处理器错误（截断到上限并替换控制字符）。
    pub fn new(message: impl Into<String>) -> Self {
        let raw = message.into();
        let mut message: String = raw
            .chars()
            .take(MAX_HANDLER_ERROR_CHARS)
            .map(|character| {
                if character.is_control() {
                    ' '
                } else {
                    character
                }
            })
            .collect();
        if message.trim().is_empty() {
            message = "Outbox 处理器未提供错误信息".to_owned();
        }
        Self { message }
    }

    /// 返回截断后的错误摘要。
    pub fn message(&self) -> &str {
        &self.message
    }
}
