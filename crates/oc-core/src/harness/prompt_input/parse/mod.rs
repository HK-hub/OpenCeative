//! 提示词输入纯函数解析入口。

mod args;
mod command;
mod mentions;
mod types;

pub(crate) use args::expand_command_template;
pub(crate) use command::parse_command;
pub(crate) use mentions::scan_mentions;
pub use types::{CommandInvocation, FileMention, LineRange, ParsedPrompt};

/// 解析完整用户提示词：起始命令 + 命令参数中的提及（或全文提及）。
pub fn parse_input(text: &str) -> ParsedPrompt {
    let command = parse_command(text);
    let body = command
        .as_ref()
        .map_or(text, |invocation| invocation.args.as_str());
    let mentions = scan_mentions(body);
    ParsedPrompt {
        text: text.to_owned(),
        command,
        skill_mentions: mentions.skills,
        file_mentions: mentions.files,
    }
}

/// 只解析提及（用于命令模板展开后的二次扫描）。
pub(crate) fn parse_mentions_only(text: &str) -> (Vec<String>, Vec<FileMention>) {
    let mentions = scan_mentions(text);
    (mentions.skills, mentions.files)
}
