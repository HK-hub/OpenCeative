//! 默认提示词输入解析器：统一处理命令、Skill、文件与附件装配。

mod commands;
mod files;
mod render;
mod skills;

use std::sync::Arc;

use crate::harness::skills::SkillCatalog;
use crate::harness::tools::WorkspaceFs;

use super::commands::CommandCatalog;
use super::constants::{BUILTIN_COMMAND_HELP, BUILTIN_COMMAND_SKILL};
use super::error::PromptInputError;
use super::parse::{self, FileMention};
use super::ports::PromptInputResolver;
use super::types::{PromptInputRequest, ResolvedPromptInput};

/// 默认提示词输入解析器。
pub struct DefaultPromptInputResolver {
    skills: Arc<dyn SkillCatalog>,
    commands: Arc<dyn CommandCatalog>,
    fs: Arc<dyn WorkspaceFs>,
}

impl DefaultPromptInputResolver {
    /// 使用三个端口构造解析器。
    pub fn new(
        skills: Arc<dyn SkillCatalog>,
        commands: Arc<dyn CommandCatalog>,
        fs: Arc<dyn WorkspaceFs>,
    ) -> Self {
        Self {
            skills,
            commands,
            fs,
        }
    }
}

impl PromptInputResolver for DefaultPromptInputResolver {
    fn resolve(
        &self,
        request: PromptInputRequest,
    ) -> Result<ResolvedPromptInput, PromptInputError> {
        if !request.settings.enabled {
            return Ok(ResolvedPromptInput {
                text: request.text,
                attachments: request.attachments,
                skills: Vec::new(),
            });
        }
        let prepared = self.prepare_text(&request)?;
        let (skill_blocks, activations) = skills::resolve_skills(
            self.skills.as_ref(),
            &prepared.skill_mentions,
            &request.cwd,
            request.settings,
        )?;
        if let Some(required) = &prepared.required_skill
            && !activations
                .iter()
                .any(|activation| &activation.name == required)
        {
            return Err(PromptInputError::SkillNotFound(required.clone()));
        }
        let (file_blocks, media_attachments) = files::resolve_files(
            self.fs.as_ref(),
            &prepared.file_mentions,
            &request.cwd,
            &request.additional_dirs,
            request.settings,
            request.attachments.len(),
        )?;
        let mut attachments = request.attachments;
        attachments.extend(media_attachments);
        if attachments.len() > request.settings.max_attachments {
            return Err(PromptInputError::TooManyAttachments(
                request.settings.max_attachments,
            ));
        }
        let text = render::compose(&skill_blocks, &prepared.text, &file_blocks);
        Ok(ResolvedPromptInput {
            text,
            attachments,
            skills: activations,
        })
    }
}

struct PreparedText {
    text: String,
    skill_mentions: Vec<String>,
    file_mentions: Vec<FileMention>,
    required_skill: Option<String>,
}

impl DefaultPromptInputResolver {
    fn prepare_text(&self, request: &PromptInputRequest) -> Result<PreparedText, PromptInputError> {
        if !request.settings.commands_enabled {
            let (skill_mentions, file_mentions) = parse::parse_mentions_only(&request.text);
            return Ok(PreparedText {
                text: request.text.clone(),
                skill_mentions,
                file_mentions,
                required_skill: None,
            });
        }
        let parsed = parse::parse_input(&request.text);
        let Some(command) = parsed.command.clone() else {
            return Ok(PreparedText {
                text: request.text.clone(),
                skill_mentions: parsed.skill_mentions,
                file_mentions: parsed.file_mentions,
                required_skill: None,
            });
        };
        if command.args.chars().count() > request.settings.max_command_args_chars {
            return Err(PromptInputError::CommandArgsTooLong {
                max: request.settings.max_command_args_chars,
            });
        }
        match command.name.as_str() {
            BUILTIN_COMMAND_HELP => Ok(PreparedText {
                text: commands::build_help_prompt(
                    self.commands.as_ref(),
                    self.skills.as_ref(),
                    &request.cwd,
                )?,
                skill_mentions: Vec::new(),
                file_mentions: Vec::new(),
                required_skill: None,
            }),
            BUILTIN_COMMAND_SKILL => self.prepare_skill_command(&command.args),
            _ => self.prepare_custom_command(request, &command),
        }
    }

    fn prepare_skill_command(&self, args: &str) -> Result<PreparedText, PromptInputError> {
        let (name, rest) = commands::parse_skill_command(args)?;
        let (skill_mentions, file_mentions) = parse::parse_mentions_only(rest);
        let mut all_skills = vec![name.clone()];
        all_skills.extend(
            skill_mentions
                .into_iter()
                .filter(|candidate| candidate != &name),
        );
        Ok(PreparedText {
            text: rest.to_owned(),
            skill_mentions: all_skills,
            file_mentions,
            required_skill: Some(name),
        })
    }

    fn prepare_custom_command(
        &self,
        request: &PromptInputRequest,
        command: &parse::CommandInvocation,
    ) -> Result<PreparedText, PromptInputError> {
        let definition = self
            .commands
            .get(&command.name, &request.cwd)?
            .ok_or_else(|| PromptInputError::CommandNotFound(command.name.clone()))?;
        let expanded = parse::expand_command_template(&definition.template, &command.args);
        let (skill_mentions, file_mentions) = parse::parse_mentions_only(&expanded);
        Ok(PreparedText {
            text: expanded,
            skill_mentions,
            file_mentions,
            required_skill: None,
        })
    }
}
