//! 会话分叉计划构造：消息复制、分叉基线检查点与会话配置覆盖。

use oc_protocol::CheckpointWorkspaceStatus;
use serde_json::Value;

use crate::config_system::{ConfigScopeType, ConfigWrite};
use crate::domain::repositories::{
    CheckpointRecord, ForkCheckpointPlan, ForkMessageCopy, Repositories,
};
use crate::harness::session_fork::error::ForkError;

const FORK_ACTOR: &str = "session_fork";
const FORK_REASON: &str = "session_fork";

pub(super) async fn copy_session_config(
    repos: &Repositories,
    source_session_id: &str,
    target_session_id: &str,
) -> Result<(), ForkError> {
    let values = repos
        .configs
        .list_scope_values(ConfigScopeType::Session, source_session_id)
        .await?;
    for value in values {
        repos
            .configs
            .set_value(ConfigWrite {
                config_key: value.config_key,
                scope_type: ConfigScopeType::Session,
                scope_id: target_session_id.to_owned(),
                value: value.value,
                expected_version: None,
                actor: FORK_ACTOR.to_owned(),
                reason: Some(FORK_REASON.to_owned()),
            })
            .await?;
    }
    Ok(())
}

pub(super) async fn set_override(
    repos: &Repositories,
    target_session_id: &str,
    key: &str,
    value: Value,
) -> Result<(), ForkError> {
    repos
        .configs
        .set_value(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::Session,
            scope_id: target_session_id.to_owned(),
            value,
            expected_version: None,
            actor: FORK_ACTOR.to_owned(),
            reason: Some(FORK_REASON.to_owned()),
        })
        .await?;
    Ok(())
}

pub(super) fn message_copy(message: &oc_protocol::MessageNode) -> ForkMessageCopy {
    ForkMessageCopy {
        role: message.role,
        content: message.content.clone(),
        attachments: message.attachments.clone(),
        reasoning: message.reasoning.clone(),
        tool_calls: message.tool_calls.clone(),
        tool_call_id: message.tool_call_id.clone(),
        created_at_ms: message.created_at_ms,
    }
}

pub(super) fn fork_checkpoint_plan(
    source: Option<&CheckpointRecord>,
    todos_json: String,
    now_ms: u64,
) -> ForkCheckpointPlan {
    match source {
        Some(checkpoint) => ForkCheckpointPlan {
            workspace_backend: checkpoint.workspace_backend.clone(),
            workspace_ref: checkpoint.workspace_ref.clone(),
            workspace_status: CheckpointWorkspaceStatus::Captured,
            file_count: checkpoint.file_count,
            total_bytes: checkpoint.total_bytes,
            todos_json,
            origin_checkpoint_id: Some(checkpoint.id.clone()),
            created_at_ms: now_ms,
        },
        None => ForkCheckpointPlan {
            workspace_backend: None,
            workspace_ref: None,
            workspace_status: CheckpointWorkspaceStatus::Unsupported,
            file_count: 0,
            total_bytes: 0,
            todos_json,
            origin_checkpoint_id: None,
            created_at_ms: now_ms,
        },
    }
}
