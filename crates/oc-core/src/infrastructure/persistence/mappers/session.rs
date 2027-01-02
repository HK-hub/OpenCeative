//! 会话与 worktree 实体到协议 DTO 映射。

use oc_protocol::{Session, SessionController, WorktreeRef};

use super::common::{to_u32, to_u64};
use crate::domain::error::StoreError;
use crate::infrastructure::persistence::entities;

/// 解码持久化的附加工作目录 JSON 数组。
pub(crate) fn decode_additional_dirs(raw: &str) -> Result<Vec<String>, StoreError> {
    Ok(serde_json::from_str(raw)?)
}

pub(crate) fn session_to_domain(
    model: entities::session::Model,
    worktree: Option<entities::worktree::Model>,
) -> Result<Session, StoreError> {
    let controller = model
        .controller_client_id
        .map(|client_id| SessionController {
            client_id,
            lease_epoch: to_u64(model.controller_lease_epoch),
        });
    let worktree = worktree.map(|worktree| WorktreeRef {
        branch: worktree.branch,
        base_branch: worktree.base_branch,
        path: worktree.path,
    });
    let additional_dirs = decode_additional_dirs(&model.additional_dirs)?;
    Ok(Session {
        id: model.id,
        project_id: model.project_id,
        mode: model.mode,
        agent_profile: model.agent_profile,
        title: model.title,
        cwd: model.cwd,
        additional_dirs,
        worktree,
        parent_session_id: model.parent_session_id,
        delegation_depth: to_u32(model.delegation_depth),
        controller,
        forked_from_session_id: model.forked_from_session_id,
        forked_from_message_id: model.forked_from_message_id,
        forked_at_ms: model.forked_at_ms.map(to_u64),
        created_at_ms: to_u64(model.created_at_ms),
        updated_at_ms: to_u64(model.updated_at_ms),
    })
}
