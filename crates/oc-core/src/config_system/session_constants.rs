//! 会话检查点与 Inbox 配置键。

/// 配置键：是否启用会话检查点。
pub const KEY_CHECKPOINT_ENABLED: &str = "checkpoint.enabled";
/// 配置键：是否在 turn 开始前自动捕获检查点。
pub const KEY_CHECKPOINT_CAPTURE_ON_TURN_START: &str = "checkpoint.capture_on_turn_start";
/// 配置键：工作区快照是否包含被忽略文件。
pub const KEY_CHECKPOINT_INCLUDE_IGNORED_FILES: &str = "checkpoint.include_ignored_files";
/// 配置键：工作区快照排除 glob 列表。
pub const KEY_CHECKPOINT_EXCLUDE_GLOBS: &str = "checkpoint.exclude_globs";
/// 配置键：工作区快照最大文件数。
pub const KEY_CHECKPOINT_MAX_FILES: &str = "checkpoint.max_files";
/// 配置键：工作区快照单文件字节上限。
pub const KEY_CHECKPOINT_MAX_FILE_BYTES: &str = "checkpoint.max_file_bytes";
/// 配置键：工作区快照总字节上限。
pub const KEY_CHECKPOINT_MAX_TOTAL_BYTES: &str = "checkpoint.max_total_bytes";
/// 配置键：单会话检查点保留数量。
pub const KEY_CHECKPOINT_RETENTION_COUNT: &str = "checkpoint.retention_count";
/// 配置键：检查点工作区操作超时（毫秒）。
pub const KEY_CHECKPOINT_OPERATION_TIMEOUT_MS: &str = "checkpoint.operation_timeout_ms";

/// 配置键：Inbox 最大 pending 数量。
pub const KEY_INBOX_MAX_PENDING_ITEMS: &str = "inbox.max_pending_items";
/// 配置键：Inbox 单条消息最大字符数。
pub const KEY_INBOX_MAX_CONTENT_CHARS: &str = "inbox.max_content_chars";
/// 配置键：Inbox 单条消息最大附件数。
pub const KEY_INBOX_MAX_ATTACHMENTS: &str = "inbox.max_attachments";
/// 配置键：自动推进是否要求有效 controller。
pub const KEY_INBOX_REQUIRE_CONTROLLER: &str = "inbox.require_controller";
/// 配置键：controller claim 后是否自动唤醒队列。
pub const KEY_INBOX_AUTO_START_ON_CONTROLLER_CLAIM: &str = "inbox.auto_start_on_controller_claim";
/// 配置键：每会话保留的终态消息数量。
pub const KEY_INBOX_MAX_TERMINAL_ITEMS: &str = "inbox.max_terminal_items";
