//! 会话分叉参数校验：标题、模式、Agent Profile、模型、权限模式与工作区路径。

use std::path::{Path, PathBuf};

use oc_protocol::{Session, SessionForkParams, SessionForkWorkspace, modes};

use crate::harness::agent::AgentRegistry;
use crate::harness::mode::ModeRegistry;
use crate::harness::policy::PermissionMode;
use crate::harness::session_fork::error::ForkError;

const MAX_FORK_TITLE_CHARS: usize = 200;
const MAX_FORK_MODEL_CHARS: usize = 256;
const FORK_TITLE_SUFFIX: &str = " (fork)";
const DEFAULT_FORK_TITLE: &str = "fork";
const WORKSPACE_MODE_INHERIT: &str = "inherit";
const WORKSPACE_MODE_NEW_WORKTREE: &str = "new_worktree";

pub(super) fn resolve_title(
    source_title: &str,
    requested: Option<String>,
) -> Result<String, ForkError> {
    match requested {
        Some(title) => {
            let trimmed = title.trim();
            if trimmed.is_empty()
                || trimmed.chars().count() > MAX_FORK_TITLE_CHARS
                || trimmed.chars().any(char::is_control)
            {
                return Err(ForkError::InvalidOverride(format!(
                    "标题必须为 1..={MAX_FORK_TITLE_CHARS} 个不含控制字符的字符"
                )));
            }
            Ok(trimmed.to_owned())
        }
        None => {
            let base = source_title.trim();
            if base.is_empty() {
                return Ok(DEFAULT_FORK_TITLE.to_owned());
            }
            let suffix_len = FORK_TITLE_SUFFIX.chars().count();
            let keep = MAX_FORK_TITLE_CHARS.saturating_sub(suffix_len);
            let prefix: String = base.chars().take(keep).collect();
            Ok(format!("{prefix}{FORK_TITLE_SUFFIX}"))
        }
    }
}

pub(super) fn validate_mode(
    params: &SessionForkParams,
    source: &Session,
    modes_registry: &ModeRegistry,
) -> Result<String, ForkError> {
    let mode = params.mode.clone().unwrap_or_else(|| source.mode.clone());
    if !modes::is_valid(&mode) || modes_registry.get(&mode).is_none() {
        return Err(ForkError::InvalidOverride(format!(
            "不支持的工作模式：{mode}"
        )));
    }
    Ok(mode)
}

pub(super) fn validate_profile(
    params: &SessionForkParams,
    source: &Session,
    agents: &AgentRegistry,
) -> Result<Option<String>, ForkError> {
    let profile = params
        .agent_profile
        .clone()
        .or_else(|| source.agent_profile.clone());
    if let Some(profile) = &profile
        && agents.profile(profile).is_none()
    {
        return Err(ForkError::InvalidOverride(format!(
            "不支持的 Agent Profile：{profile}"
        )));
    }
    Ok(profile)
}

pub(super) fn validate_model(model: Option<String>) -> Result<Option<String>, ForkError> {
    let Some(model) = model else {
        return Ok(None);
    };
    let trimmed = model.trim();
    if trimmed.is_empty()
        || trimmed != model
        || trimmed.chars().count() > MAX_FORK_MODEL_CHARS
        || trimmed.chars().any(char::is_control)
    {
        return Err(ForkError::InvalidOverride(format!(
            "模型标识必须为 1..={MAX_FORK_MODEL_CHARS} 个不含控制字符的字符"
        )));
    }
    Ok(Some(trimmed.to_owned()))
}

pub(super) fn validate_permission_mode(mode: Option<String>) -> Result<Option<String>, ForkError> {
    let Some(mode) = mode else {
        return Ok(None);
    };
    if PermissionMode::parse(&mode).is_none() {
        return Err(ForkError::InvalidOverride(format!(
            "不支持的权限模式：{mode}"
        )));
    }
    Ok(Some(mode))
}

pub(super) fn canonical_dir(raw: &str) -> Result<PathBuf, ForkError> {
    let path = std::fs::canonicalize(raw)
        .map_err(|error| ForkError::InvalidOverride(format!("cwd 覆盖不可访问：{error}")))?;
    if !path.is_dir() {
        return Err(ForkError::InvalidOverride("cwd 覆盖不是目录".to_owned()));
    }
    Ok(path)
}

pub(super) fn same_path(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => left == right,
    }
}

pub(super) fn workspace_mode(workspace: &SessionForkWorkspace) -> &'static str {
    match workspace {
        SessionForkWorkspace::Inherit => WORKSPACE_MODE_INHERIT,
        SessionForkWorkspace::NewWorktree { .. } => WORKSPACE_MODE_NEW_WORKTREE,
    }
}
