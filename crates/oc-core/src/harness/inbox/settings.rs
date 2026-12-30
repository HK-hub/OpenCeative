//! 持久化消息队列（Inbox）配置。

use serde::{Deserialize, Serialize};

use crate::config_system::{
    KEY_INBOX_MAX_ATTACHMENTS, KEY_INBOX_MAX_CONTENT_CHARS, KEY_INBOX_MAX_PENDING_ITEMS,
    KEY_INBOX_MAX_TERMINAL_ITEMS,
};

/// 默认最大 pending 条数。
pub const DEFAULT_INBOX_MAX_PENDING_ITEMS: usize = 100;
/// 默认单条消息最大字符数。
pub const DEFAULT_INBOX_MAX_CONTENT_CHARS: usize = 100_000;
/// 默认单条消息最大附件数。
pub const DEFAULT_INBOX_MAX_ATTACHMENTS: usize = 16;
/// 默认终态行保留数。
pub const DEFAULT_INBOX_MAX_TERMINAL_ITEMS: usize = 500;
/// 最大 pending 上限。
pub const MAX_INBOX_MAX_PENDING_ITEMS: usize = 1_000;
/// 单条内容上限。
pub const MAX_INBOX_MAX_CONTENT_CHARS: usize = 1_000_000;
/// 附件上限。
pub const MAX_INBOX_MAX_ATTACHMENTS: usize = 64;
/// 终态保留上限。
pub const MAX_INBOX_MAX_TERMINAL_ITEMS: usize = 10_000;

/// Inbox 配置错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InboxSettingsError {
    /// 数值超出范围。
    #[error("{key} 必须在 {min}..={max} 范围内")]
    OutOfRange {
        /// 配置键。
        key: &'static str,
        /// 下限。
        min: u64,
        /// 上限。
        max: u64,
    },
}

/// Inbox 运行配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InboxSettings {
    /// 最大 pending 条数。
    pub max_pending_items: usize,
    /// 单条消息最大字符数。
    pub max_content_chars: usize,
    /// 单条消息最大附件数。
    pub max_attachments: usize,
    /// 自动推进是否要求 controller。
    pub require_controller: bool,
    /// controller claim 后是否自动唤醒。
    pub auto_start_on_controller_claim: bool,
    /// 每会话保留终态行数。
    pub max_terminal_items: usize,
}

impl Default for InboxSettings {
    fn default() -> Self {
        Self {
            max_pending_items: DEFAULT_INBOX_MAX_PENDING_ITEMS,
            max_content_chars: DEFAULT_INBOX_MAX_CONTENT_CHARS,
            max_attachments: DEFAULT_INBOX_MAX_ATTACHMENTS,
            require_controller: true,
            auto_start_on_controller_claim: true,
            max_terminal_items: DEFAULT_INBOX_MAX_TERMINAL_ITEMS,
        }
    }
}

impl InboxSettings {
    /// 校验数值范围。
    pub fn validate(&self) -> Result<(), InboxSettingsError> {
        check_range(
            KEY_INBOX_MAX_PENDING_ITEMS,
            self.max_pending_items as u64,
            1,
            MAX_INBOX_MAX_PENDING_ITEMS as u64,
        )?;
        check_range(
            KEY_INBOX_MAX_CONTENT_CHARS,
            self.max_content_chars as u64,
            1,
            MAX_INBOX_MAX_CONTENT_CHARS as u64,
        )?;
        check_range(
            KEY_INBOX_MAX_ATTACHMENTS,
            self.max_attachments as u64,
            0,
            MAX_INBOX_MAX_ATTACHMENTS as u64,
        )?;
        check_range(
            KEY_INBOX_MAX_TERMINAL_ITEMS,
            self.max_terminal_items as u64,
            0,
            MAX_INBOX_MAX_TERMINAL_ITEMS as u64,
        )?;
        Ok(())
    }
}

fn check_range(
    key: &'static str,
    value: u64,
    min: u64,
    max: u64,
) -> Result<(), InboxSettingsError> {
    if !(min..=max).contains(&value) {
        return Err(InboxSettingsError::OutOfRange { key, min, max });
    }
    Ok(())
}
