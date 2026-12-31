//! 内置命令展开与帮助提示词构造。

use std::path::Path;

use crate::harness::skills::SkillCatalog;

use super::super::commands::CommandCatalog;
use super::super::error::PromptInputError;

const HELP_PROMPT_HEADER: &str = "用户请求查看帮助。请仅根据以下清单，用简洁的中文条目向用户说明可用命令与技能；不要调用工具，不要补充清单外内容。";
const HELP_BUILTIN_HEADER: &str = "\n\n内置命令：";
const HELP_HELP_LINE: &str = "\n- /help：显示当前可用的命令与技能";
const HELP_SKILL_LINE: &str = "\n- /skill <name> [args]：显式调用指定 Skill";
const HELP_CUSTOM_HEADER: &str = "\n\n自定义命令：";
const HELP_CUSTOM_DEFAULT_DESCRIPTION: &str = "自定义命令";
const HELP_SKILLS_HEADER: &str = "\n\n可用技能：";
const HELP_SKILLS_UNAVAILABLE: &str = "\n- （技能目录暂不可用）";
const SKILL_COMMAND_NAME: &str = "skill";
const HELP_COMMAND_NAME: &str = "help";

/// 解析 `/skill <name> [args]`，返回技能名与剩余用户文本。
pub(crate) fn parse_skill_command(args: &str) -> Result<(String, &str), PromptInputError> {
    let trimmed = args.trim_start();
    if trimmed.is_empty() {
        return Err(PromptInputError::SkillNameRequired);
    }
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    let name = trimmed[..end]
        .trim_matches(|ch| ch == '"' || ch == '\'')
        .trim();
    if name.is_empty() {
        return Err(PromptInputError::SkillNameRequired);
    }
    Ok((name.to_owned(), trimmed[end..].trim_start()))
}

/// 构造 `/help` 的提示词展开文本。
pub(crate) fn build_help_prompt(
    commands: &dyn CommandCatalog,
    skills: &dyn SkillCatalog,
    cwd: &Path,
) -> Result<String, PromptInputError> {
    let mut output = String::from(HELP_PROMPT_HEADER);
    output.push_str(HELP_BUILTIN_HEADER);
    output.push_str(HELP_HELP_LINE);
    output.push_str(HELP_SKILL_LINE);
    let custom: Vec<_> = commands
        .list(cwd)?
        .into_iter()
        .filter(|definition| {
            !matches!(
                definition.name.as_str(),
                HELP_COMMAND_NAME | SKILL_COMMAND_NAME
            )
        })
        .collect();
    if !custom.is_empty() {
        output.push_str(HELP_CUSTOM_HEADER);
        for definition in custom {
            output.push('\n');
            output.push_str("- /");
            output.push_str(&definition.name);
            output.push('：');
            output.push_str(
                definition
                    .description
                    .as_deref()
                    .unwrap_or(HELP_CUSTOM_DEFAULT_DESCRIPTION),
            );
        }
    }
    output.push_str(HELP_SKILLS_HEADER);
    match skills.list(cwd) {
        Ok(list) if !list.is_empty() => {
            for skill in list {
                output.push_str("\n- ");
                output.push_str(&skill.name);
                output.push('：');
                output.push_str(&skill.description);
            }
        }
        Ok(_) => output.push_str("\n- （暂无可用技能）"),
        Err(error) => {
            tracing::warn!(error = %error, "读取技能目录失败，/help 技能列表不可用");
            output.push_str(HELP_SKILLS_UNAVAILABLE);
        }
    }
    Ok(output)
}
