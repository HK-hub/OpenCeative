//! Turn 生命周期内部请求类型与工作目录解析。

use std::path::PathBuf;

use oc_protocol::MessageAttachment;

use crate::harness::error::HarnessError;
use crate::harness::model_policy::ModelExecutionPolicy;

use super::super::types::TurnIdentifiers;

pub(in crate::harness::driver) struct TurnInvocation {
    pub(in crate::harness::driver) prompt: Option<String>,
    pub(in crate::harness::driver) attachments: Vec<MessageAttachment>,
    pub(in crate::harness::driver) cwd_override: Option<PathBuf>,
    pub(in crate::harness::driver) identifiers: Option<TurnIdentifiers>,
    pub(in crate::harness::driver) from_inbox: bool,
    pub(in crate::harness::driver) model_policy: Option<ModelExecutionPolicy>,
    /// 是否对直接用户提示词执行 `@file`/`$skill`/`/command` 解析。
    /// Goal 自动续跑等内部合成提示必须为 `false`。
    pub(in crate::harness::driver) resolve_input: bool,
}

/// 解析本次 turn 的实际工作目录：显式覆盖必须存在且为目录，否则 fail closed。
pub(in crate::harness::driver) fn resolve_effective_cwd(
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
