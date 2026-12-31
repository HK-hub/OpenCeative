//! 文件系统命令目录：`~/.opencreative/commands` 与 `<workspace>/.opencreative/commands`。
//!
//! 只读取普通 `.md` 文件并跳过符号链接；嵌套目录以 `:` 映射到命令名
//! （`team/review.md` → `team:review`）；项目命令覆盖用户同名命令。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::frontmatter::parse_command_file;
use super::types::{CommandDefinition, CommandSource};
use crate::harness::prompt_input::constants::{
    APP_DIR, COMMAND_EXTENSION, COMMAND_NESTED_SEPARATOR, COMMANDS_DIR, MAX_COMMAND_DEPTH,
    MAX_COMMAND_FILE_BYTES, MAX_COMMANDS,
};
use crate::harness::prompt_input::error::PromptInputError;
use crate::harness::skills::home_dir;

/// 斜杠命令目录端口。
pub trait CommandCatalog: Send + Sync {
    /// 读取单条命令；不存在返回 `Ok(None)`。
    fn get(
        &self,
        name: &str,
        workspace: &Path,
    ) -> Result<Option<CommandDefinition>, PromptInputError>;
    /// 按名称排序列出全部自定义命令。
    fn list(&self, workspace: &Path) -> Result<Vec<CommandDefinition>, PromptInputError>;
}

/// 基于文件系统的自定义命令目录。
#[derive(Debug, Clone, Default)]
pub struct FileCommandCatalog {
    user_root: Option<PathBuf>,
}

impl FileCommandCatalog {
    /// 使用 `~/.opencreative/commands` 作为用户级根目录。
    pub fn user_default() -> Self {
        Self {
            user_root: home_dir().map(|home| home.join(APP_DIR).join(COMMANDS_DIR)),
        }
    }

    /// 显式指定用户级根目录（测试或自定义部署）。
    pub fn with_user_root(root: PathBuf) -> Self {
        Self {
            user_root: Some(root),
        }
    }

    fn index(
        &self,
        workspace: &Path,
    ) -> Result<BTreeMap<String, CommandDefinition>, PromptInputError> {
        let mut commands = BTreeMap::new();
        if let Some(user_root) = &self.user_root {
            scan_root(&mut commands, user_root, user_root, CommandSource::User, 0)?;
        }
        let project_root = workspace.join(APP_DIR).join(COMMANDS_DIR);
        scan_root(
            &mut commands,
            &project_root,
            &project_root,
            CommandSource::Project,
            0,
        )?;
        Ok(commands)
    }
}

impl CommandCatalog for FileCommandCatalog {
    fn get(
        &self,
        name: &str,
        workspace: &Path,
    ) -> Result<Option<CommandDefinition>, PromptInputError> {
        Ok(self.index(workspace)?.remove(name))
    }

    fn list(&self, workspace: &Path) -> Result<Vec<CommandDefinition>, PromptInputError> {
        Ok(self.index(workspace)?.into_values().collect())
    }
}

fn scan_root(
    commands: &mut BTreeMap<String, CommandDefinition>,
    root: &Path,
    base: &Path,
    source: CommandSource,
    depth: usize,
) -> Result<(), PromptInputError> {
    if depth > MAX_COMMAND_DEPTH || commands.len() >= MAX_COMMANDS {
        return Ok(());
    }
    let entries = match std::fs::read_dir(root) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(io_error(root, error)),
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if commands.len() >= MAX_COMMANDS {
            break;
        }
        scan_entry(commands, base, source, depth, &path)?;
    }
    Ok(())
}

fn scan_entry(
    commands: &mut BTreeMap<String, CommandDefinition>,
    base: &Path,
    source: CommandSource,
    depth: usize,
    path: &Path,
) -> Result<(), PromptInputError> {
    let Ok(file_type) = std::fs::symlink_metadata(path).map(|meta| meta.file_type()) else {
        return Ok(());
    };
    if file_type.is_symlink() {
        return Ok(());
    }
    if file_type.is_dir() {
        return scan_root(commands, path, base, source, depth + 1);
    }
    if !file_type.is_file()
        || path.extension().and_then(|ext| ext.to_str()) != Some(COMMAND_EXTENSION)
    {
        return Ok(());
    }
    let Some(name) = command_name(base, path) else {
        return Ok(());
    };
    let Ok(content) = std::fs::read_to_string(path) else {
        return Ok(());
    };
    if content.len() > MAX_COMMAND_FILE_BYTES {
        tracing::warn!(path = %path.display(), "命令文件超过大小上限，已跳过");
        return Ok(());
    }
    let (description, template) = parse_command_file(&content);
    if template.trim().is_empty() {
        return Ok(());
    }
    commands.insert(
        name.clone(),
        CommandDefinition {
            name,
            description,
            template,
            source,
        },
    );
    Ok(())
}

fn io_error(path: &Path, error: std::io::Error) -> PromptInputError {
    PromptInputError::Io(format!("{}: {error}", path.display()))
}

fn command_name(base: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(base).ok()?;
    let mut components = Vec::new();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            return None;
        };
        components.push(part.to_str()?.to_owned());
    }
    let last = components.pop()?;
    let stem = last.strip_suffix(".md")?;
    components.push(stem.to_owned());
    for component in &components {
        if !valid_segment(component) {
            return None;
        }
    }
    Some(components.join(&COMMAND_NESTED_SEPARATOR.to_string()))
}

fn valid_segment(segment: &str) -> bool {
    let bytes = segment.as_bytes();
    let Some(first) = bytes.first().copied() else {
        return false;
    };
    first.is_ascii_alphanumeric()
        && bytes[1..]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}
