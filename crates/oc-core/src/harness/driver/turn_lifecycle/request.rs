//! Turn 生命周期内部请求类型与工作目录解析。

use std::path::{Path, PathBuf};
use std::sync::Arc;

use oc_protocol::{MessageAttachment, Session};
use tokio::sync::watch;

use crate::harness::error::HarnessError;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::settings::HarnessSettings;

use super::super::types::TurnIdentifiers;

pub(super) struct TurnInvocation {
    pub(super) prompt: Option<String>,
    pub(super) attachments: Vec<MessageAttachment>,
    pub(super) cwd_override: Option<PathBuf>,
    pub(super) identifiers: Option<TurnIdentifiers>,
    pub(super) from_inbox: bool,
    pub(super) model_policy: Option<ModelExecutionPolicy>,
}

pub(super) struct SingleTurnRequest<'a> {
    pub(super) session: &'a Session,
    pub(super) settings: &'a Arc<HarnessSettings>,
    pub(super) allowed_tools: Option<Vec<String>>,
    pub(super) cwd: &'a Path,
    pub(super) prompt: Option<String>,
    pub(super) attachments: Vec<MessageAttachment>,
    pub(super) from_inbox: bool,
    pub(super) model_policy: Option<ModelExecutionPolicy>,
    pub(super) identifiers: Option<TurnIdentifiers>,
    pub(super) cancel: watch::Receiver<bool>,
}

/// 解析本次 turn 的实际工作目录：显式覆盖必须存在且为目录，否则 fail closed。
pub(super) fn resolve_effective_cwd(
    session_cwd: &str,
    cwd_override: Option<PathBuf>,
) -> Result<PathBuf, HarnessError> {
    match cwd_override {
        Some(path) if path.is_dir() => Ok(path),
        Some(path) => Err(HarnessError::InvalidWorkingDirectory(
            path.display().to_string(),
        )),
        None => Ok(PathBuf::from(session_cwd)),
    }
}
