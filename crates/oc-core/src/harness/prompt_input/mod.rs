//! 多模态提示词输入解析：`@file`、`$skill`、消息起始 `/command` 与附件材料化。
//!
//! 边界：本模块只负责语法扫描、预算编排与端口适配，不直接访问 Provider、
//! Repository 或 RPC；文件/技能/命令读取分别经
//! [`crate::harness::tools::WorkspaceFs`]、[`crate::harness::skills::SkillCatalog`]
//! 与 [`CommandCatalog`] 端口完成。解析在 Turn 启动前由驱动调用，Skill 显式
//! 调用会返回激活作用域供 `LoopState` 收窄工具白名单与模型覆盖。

mod commands;
mod constants;
mod error;
mod parse;
mod ports;
mod resolve;
mod settings;
mod types;

pub use commands::{CommandCatalog, CommandDefinition, CommandSource, FileCommandCatalog};
pub use error::PromptInputError;
pub use parse::{CommandInvocation, FileMention, LineRange, ParsedPrompt, parse_input};
pub use ports::PromptInputResolver;
pub use resolve::DefaultPromptInputResolver;
pub use settings::{
    DEFAULT_PROMPT_INPUT_COMMANDS_ENABLED, DEFAULT_PROMPT_INPUT_ENABLED,
    DEFAULT_PROMPT_INPUT_MAX_ATTACHMENT_BYTES, DEFAULT_PROMPT_INPUT_MAX_ATTACHMENTS,
    DEFAULT_PROMPT_INPUT_MAX_COMMAND_ARGS_CHARS, DEFAULT_PROMPT_INPUT_MAX_FILE_BYTES,
    DEFAULT_PROMPT_INPUT_MAX_FILES, DEFAULT_PROMPT_INPUT_MAX_LIST_ENTRIES,
    DEFAULT_PROMPT_INPUT_MAX_SKILL_CHARS, DEFAULT_PROMPT_INPUT_MAX_SKILLS,
    DEFAULT_PROMPT_INPUT_MAX_TOTAL_BYTES, MAX_PROMPT_INPUT_ATTACHMENT_BYTES,
    MAX_PROMPT_INPUT_ATTACHMENTS, MAX_PROMPT_INPUT_COMMAND_ARGS_CHARS, MAX_PROMPT_INPUT_FILE_BYTES,
    MAX_PROMPT_INPUT_FILES, MAX_PROMPT_INPUT_LIST_ENTRIES, MAX_PROMPT_INPUT_SKILL_CHARS,
    MAX_PROMPT_INPUT_SKILLS, MAX_PROMPT_INPUT_TOTAL_BYTES, PromptInputSettings,
};
pub use types::{PromptInputRequest, PromptSkillActivation, ResolvedPromptInput};

pub(crate) use constants::PROMPT_INPUT_FAILURE_CODE;
#[cfg(test)]
pub(crate) use parse::expand_command_template;
