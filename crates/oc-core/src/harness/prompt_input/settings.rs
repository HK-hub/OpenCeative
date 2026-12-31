//! 提示词输入配置：开关、数量与字节预算。

use serde::{Deserialize, Serialize};

/// 默认启用输入解析。
pub const DEFAULT_PROMPT_INPUT_ENABLED: bool = true;
/// 默认启用斜杠命令。
pub const DEFAULT_PROMPT_INPUT_COMMANDS_ENABLED: bool = true;
/// 默认单条消息最大文件引用数。
pub const DEFAULT_PROMPT_INPUT_MAX_FILES: usize = 16;
/// 默认单个文本文件最大字节数（64 KiB）。
pub const DEFAULT_PROMPT_INPUT_MAX_FILE_BYTES: usize = 65_536;
/// 默认内联文本总字节上限（256 KiB）。
pub const DEFAULT_PROMPT_INPUT_MAX_TOTAL_BYTES: usize = 262_144;
/// 默认单个图片/PDF 附件最大字节数（10 MiB）。
pub const DEFAULT_PROMPT_INPUT_MAX_ATTACHMENT_BYTES: usize = 10_485_760;
/// 默认单条消息最大附件总数。
pub const DEFAULT_PROMPT_INPUT_MAX_ATTACHMENTS: usize = 16;
/// 默认单条消息最大 Skill 引用数。
pub const DEFAULT_PROMPT_INPUT_MAX_SKILLS: usize = 4;
/// 默认单个 Skill 正文字符上限。
pub const DEFAULT_PROMPT_INPUT_MAX_SKILL_CHARS: usize = 16_000;
/// 默认命令参数最大字符数。
pub const DEFAULT_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS: usize = 4_000;
/// 默认目录清单最大条目数。
pub const DEFAULT_PROMPT_INPUT_MAX_LIST_ENTRIES: usize = 200;

/// 单文件引用数量上限。
pub const MAX_PROMPT_INPUT_FILES: usize = 64;
/// 单文本文件字节上限。
pub const MAX_PROMPT_INPUT_FILE_BYTES: usize = 1_048_576;
/// 内联文本总字节上限。
pub const MAX_PROMPT_INPUT_TOTAL_BYTES: usize = 4_194_304;
/// 单附件字节上限。
pub const MAX_PROMPT_INPUT_ATTACHMENT_BYTES: usize = 33_554_432;
/// 附件总数上限。
pub const MAX_PROMPT_INPUT_ATTACHMENTS: usize = 64;
/// 单条消息 Skill 数量上限。
pub const MAX_PROMPT_INPUT_SKILLS: usize = 16;
/// 单 Skill 正文字符上限。
pub const MAX_PROMPT_INPUT_SKILL_CHARS: usize = 200_000;
/// 命令参数最大字符上限。
pub const MAX_PROMPT_INPUT_COMMAND_ARGS_CHARS: usize = 20_000;
/// 目录清单条目上限。
pub const MAX_PROMPT_INPUT_LIST_ENTRIES: usize = 2_000;
/// 单附件字节下限（避免配置为 0 导致所有媒体失败）。
const MIN_PROMPT_INPUT_ATTACHMENT_BYTES: usize = 1_024;

/// 提示词输入解析设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromptInputSettings {
    /// 是否启用 `@file`/`$skill`/`/command` 解析。
    pub enabled: bool,
    /// 是否启用斜杠命令展开。
    pub commands_enabled: bool,
    /// 单条消息最大文件引用数。
    pub max_file_mentions: usize,
    /// 单个文本文件读取上限（字节）。
    pub max_file_bytes: usize,
    /// 内联文本总字节上限。
    pub max_total_bytes: usize,
    /// 单个图片/PDF 附件字节上限。
    pub max_attachment_bytes: usize,
    /// 单条消息最大附件总数（含显式附件）。
    pub max_attachments: usize,
    /// 单条消息最大 Skill 引用数。
    pub max_skill_mentions: usize,
    /// 单个 Skill 正文字符上限。
    pub max_skill_chars: usize,
    /// 命令参数最大字符数。
    pub max_command_args_chars: usize,
    /// 目录引用清单最大条目数。
    pub max_list_entries: usize,
}

impl Default for PromptInputSettings {
    fn default() -> Self {
        Self {
            enabled: DEFAULT_PROMPT_INPUT_ENABLED,
            commands_enabled: DEFAULT_PROMPT_INPUT_COMMANDS_ENABLED,
            max_file_mentions: DEFAULT_PROMPT_INPUT_MAX_FILES,
            max_file_bytes: DEFAULT_PROMPT_INPUT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_PROMPT_INPUT_MAX_TOTAL_BYTES,
            max_attachment_bytes: DEFAULT_PROMPT_INPUT_MAX_ATTACHMENT_BYTES,
            max_attachments: DEFAULT_PROMPT_INPUT_MAX_ATTACHMENTS,
            max_skill_mentions: DEFAULT_PROMPT_INPUT_MAX_SKILLS,
            max_skill_chars: DEFAULT_PROMPT_INPUT_MAX_SKILL_CHARS,
            max_command_args_chars: DEFAULT_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS,
            max_list_entries: DEFAULT_PROMPT_INPUT_MAX_LIST_ENTRIES,
        }
    }
}

impl PromptInputSettings {
    /// 校验所有数量与字节预算。
    pub fn validate(&self) -> Result<(), String> {
        self.validate_file_limits()?;
        self.validate_skill_and_command_limits()?;
        Ok(())
    }

    fn validate_file_limits(&self) -> Result<(), String> {
        validate_range(
            "prompt_input.max_file_mentions",
            self.max_file_mentions,
            1,
            MAX_PROMPT_INPUT_FILES,
        )?;
        validate_range(
            "prompt_input.max_file_bytes",
            self.max_file_bytes,
            1,
            MAX_PROMPT_INPUT_FILE_BYTES,
        )?;
        validate_range(
            "prompt_input.max_total_bytes",
            self.max_total_bytes,
            1,
            MAX_PROMPT_INPUT_TOTAL_BYTES,
        )?;
        validate_range(
            "prompt_input.max_attachment_bytes",
            self.max_attachment_bytes,
            MIN_PROMPT_INPUT_ATTACHMENT_BYTES,
            MAX_PROMPT_INPUT_ATTACHMENT_BYTES,
        )?;
        validate_range(
            "prompt_input.max_attachments",
            self.max_attachments,
            0,
            MAX_PROMPT_INPUT_ATTACHMENTS,
        )
    }

    fn validate_skill_and_command_limits(&self) -> Result<(), String> {
        validate_range(
            "prompt_input.max_skill_mentions",
            self.max_skill_mentions,
            1,
            MAX_PROMPT_INPUT_SKILLS,
        )?;
        validate_range(
            "prompt_input.max_skill_chars",
            self.max_skill_chars,
            1,
            MAX_PROMPT_INPUT_SKILL_CHARS,
        )?;
        validate_range(
            "prompt_input.max_command_args_chars",
            self.max_command_args_chars,
            1,
            MAX_PROMPT_INPUT_COMMAND_ARGS_CHARS,
        )?;
        validate_range(
            "prompt_input.max_list_entries",
            self.max_list_entries,
            1,
            MAX_PROMPT_INPUT_LIST_ENTRIES,
        )
    }
}

fn validate_range(key: &str, value: usize, min: usize, max: usize) -> Result<(), String> {
    if value < min || value > max {
        return Err(format!("{key} 必须在 {min}..={max} 之间，当前为 {value}"));
    }
    Ok(())
}
