//! 子代理管理器共享辅助：派生类型、请求校验与快照构造。

use std::path::PathBuf;

use oc_protocol::Session;
use tokio::sync::OwnedSemaphorePermit;

use crate::harness::worktree::WorktreeRecord;

use super::super::child::ChildRunOutcome;
use super::super::types::{
    MAX_SUBAGENT_DESCRIPTION_CHARS, MAX_SUBAGENT_MODEL_CHARS, SubagentError, SubagentIsolation,
    SubagentProfile, SubagentRequest, SubagentSnapshot, SubagentStatus, SubagentWorktree,
};

const EMPTY_DESCRIPTION: &str = "description 不能为空";
const EMPTY_PROMPT: &str = "prompt 不能为空";
const EMPTY_TYPE: &str = "subagent_type 不能为空";

pub(super) struct PreparedSpawn {
    pub(super) parent: Session,
    pub(super) child: Session,
    pub(super) profile: SubagentProfile,
    pub(super) can_delegate: bool,
    pub(super) permit: OwnedSemaphorePermit,
    pub(super) hook_context: String,
    /// 本次子代理解析后的模型策略。
    pub(super) model_policy: crate::harness::model_policy::ModelExecutionPolicy,
    /// 请求的隔离模式。
    pub(super) isolation: SubagentIsolation,
    /// 已创建的临时 worktree（仅隔离模式）。
    pub(super) worktree: Option<WorktreeRecord>,
}

impl PreparedSpawn {
    pub(super) fn worktree_path(&self) -> Option<PathBuf> {
        self.worktree
            .as_ref()
            .map(|record| PathBuf::from(&record.path))
    }

    pub(super) fn effective_cwd(&self) -> &str {
        self.worktree
            .as_ref()
            .map_or(self.parent.cwd.as_str(), |record| record.path.as_str())
    }
}

pub(super) struct CompletionTiming {
    pub(super) started_at_ms: u64,
    pub(super) finished_at_ms: u64,
}

pub(super) fn validate_request(request: &SubagentRequest) -> Result<(), SubagentError> {
    if request.description.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_DESCRIPTION.to_owned()));
    }
    if request.description.chars().count() > MAX_SUBAGENT_DESCRIPTION_CHARS {
        return Err(SubagentError::InvalidRequest(format!(
            "description 不能超过 {MAX_SUBAGENT_DESCRIPTION_CHARS} 个字符"
        )));
    }
    if request.prompt.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_PROMPT.to_owned()));
    }
    if request.subagent_type.trim().is_empty() {
        return Err(SubagentError::InvalidRequest(EMPTY_TYPE.to_owned()));
    }
    if let Some(model) = &request.model {
        let trimmed = model.trim();
        if trimmed.is_empty()
            || trimmed.chars().count() > MAX_SUBAGENT_MODEL_CHARS
            || trimmed.chars().any(char::is_control)
        {
            return Err(SubagentError::InvalidRequest(format!(
                "model 必须为 1..={MAX_SUBAGENT_MODEL_CHARS} 个不含控制字符的字符"
            )));
        }
    }
    Ok(())
}

pub(super) fn check_depth(parent_depth: u32, max_depth: u32) -> Result<u32, SubagentError> {
    let depth = parent_depth
        .checked_add(1)
        .ok_or(SubagentError::DepthExceeded {
            attempted: u32::MAX,
            max: max_depth,
        })?;
    if depth > max_depth {
        return Err(SubagentError::DepthExceeded {
            attempted: depth,
            max: max_depth,
        });
    }
    Ok(depth)
}

pub(super) fn status_of(outcome: &ChildRunOutcome) -> SubagentStatus {
    if outcome.cancelled {
        SubagentStatus::Cancelled
    } else if outcome.error.is_some() {
        SubagentStatus::Failed
    } else {
        SubagentStatus::Succeeded
    }
}

pub(super) fn completed_snapshot(
    prepared: &PreparedSpawn,
    description: &str,
    outcome: &ChildRunOutcome,
    timing: CompletionTiming,
    worktree: Option<SubagentWorktree>,
) -> SubagentSnapshot {
    SubagentSnapshot {
        parent_session_id: prepared.parent.id.clone(),
        session_id: prepared.child.id.clone(),
        subagent_type: prepared.profile.name.clone(),
        description: description.to_owned(),
        status: status_of(outcome),
        started_at_ms: timing.started_at_ms,
        finished_at_ms: Some(timing.finished_at_ms),
        model_calls: outcome.model_calls,
        final_response: outcome.final_response.clone(),
        error: outcome.error.clone(),
        model: Some(prepared.model_policy.model.clone()),
        model_source: Some(prepared.model_policy.source.as_str().to_owned()),
        worktree,
    }
}

pub(super) fn model_unavailable(prepared: &PreparedSpawn, code: &str) -> SubagentError {
    SubagentError::ModelUnavailable {
        session_id: prepared.child.id.clone(),
        model: prepared.model_policy.model.clone(),
        model_source: prepared.model_policy.source.as_str().to_owned(),
        failure_code: code.to_owned(),
    }
}
