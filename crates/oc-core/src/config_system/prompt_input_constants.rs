//! 提示词输入配置键（`prompt_input.*`）。

/// 是否启用 `@file`/`$skill`/`/command` 解析。
pub const KEY_PROMPT_INPUT_ENABLED: &str = "prompt_input.enabled";
/// 是否启用斜杠命令展开。
pub const KEY_PROMPT_INPUT_COMMANDS_ENABLED: &str = "prompt_input.commands_enabled";
/// 单条消息最大文件引用数。
pub const KEY_PROMPT_INPUT_MAX_FILE_MENTIONS: &str = "prompt_input.max_file_mentions";
/// 单个文本文件读取字节上限。
pub const KEY_PROMPT_INPUT_MAX_FILE_BYTES: &str = "prompt_input.max_file_bytes";
/// 内联文本总字节上限。
pub const KEY_PROMPT_INPUT_MAX_TOTAL_BYTES: &str = "prompt_input.max_total_bytes";
/// 单个图片/PDF 附件字节上限。
pub const KEY_PROMPT_INPUT_MAX_ATTACHMENT_BYTES: &str = "prompt_input.max_attachment_bytes";
/// 单条消息最大附件总数。
pub const KEY_PROMPT_INPUT_MAX_ATTACHMENTS: &str = "prompt_input.max_attachments";
/// 单条消息最大 Skill 引用数。
pub const KEY_PROMPT_INPUT_MAX_SKILL_MENTIONS: &str = "prompt_input.max_skill_mentions";
/// 单个 Skill 正文字符上限。
pub const KEY_PROMPT_INPUT_MAX_SKILL_CHARS: &str = "prompt_input.max_skill_chars";
/// 命令参数最大字符数。
pub const KEY_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS: &str = "prompt_input.max_command_args_chars";
/// 目录引用清单最大条目数。
pub const KEY_PROMPT_INPUT_MAX_LIST_ENTRIES: &str = "prompt_input.max_list_entries";
