//! 会话分叉事务实现：按已确认计划复制会话、活动消息前缀、待办、worktree 与基线检查点。

use oc_protocol::{EventKind, MessageNode, Session, TodoStatus, WorktreeRef};
use sea_orm::{ActiveModelTrait, ActiveValue, ConnectionTrait};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::repositories::ForkSessionPlan;
use crate::infrastructure::persistence::entities;
use crate::infrastructure::persistence::mappers;

use super::helpers::{append_event_in_connection, new_id};

pub(super) async fn fork_session_in_tx<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
) -> Result<Session, StoreError> {
    insert_forked_session(connection, plan).await?;
    if let Some(worktree) = &plan.worktree {
        insert_worktree(
            connection,
            &plan.target_session_id,
            worktree,
            plan.forked_at_ms,
        )
        .await?;
    }
    let head_message_id = copy_messages(connection, plan).await?;
    insert_timeline(connection, plan, head_message_id.as_deref()).await?;
    insert_todos(connection, plan).await?;
    insert_fork_base_checkpoint(connection, plan, head_message_id.as_deref()).await?;
    append_session_created_event(connection, plan).await?;
    Ok(Session {
        id: plan.target_session_id.clone(),
        project_id: plan.project_id.clone(),
        mode: plan.mode.clone(),
        agent_profile: plan.agent_profile.clone(),
        title: plan.title.clone(),
        cwd: plan.cwd.clone(),
        additional_dirs: plan.additional_dirs.clone(),
        worktree: plan.worktree.clone(),
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: Some(plan.source_session_id.clone()),
        forked_from_message_id: plan.boundary_head_source_message_id.clone(),
        forked_at_ms: Some(plan.forked_at_ms),
        created_at_ms: plan.forked_at_ms,
        updated_at_ms: plan.forked_at_ms,
    })
}

async fn insert_forked_session<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
) -> Result<(), StoreError> {
    entities::session::ActiveModel {
        id: ActiveValue::Set(plan.target_session_id.clone()),
        project_id: ActiveValue::Set(plan.project_id.clone()),
        mode: ActiveValue::Set(plan.mode.clone()),
        agent_profile: ActiveValue::Set(plan.agent_profile.clone()),
        title: ActiveValue::Set(plan.title.clone()),
        cwd: ActiveValue::Set(plan.cwd.clone()),
        additional_dirs: ActiveValue::Set(serde_json::to_string(&plan.additional_dirs)?),
        parent_session_id: ActiveValue::Set(None),
        delegation_depth: ActiveValue::Set(0),
        controller_client_id: ActiveValue::Set(None),
        controller_lease_epoch: ActiveValue::Set(0),
        forked_from_session_id: ActiveValue::Set(Some(plan.source_session_id.clone())),
        forked_from_message_id: ActiveValue::Set(plan.boundary_head_source_message_id.clone()),
        forked_at_ms: ActiveValue::Set(Some(mappers::to_i64(plan.forked_at_ms))),
        archived: ActiveValue::Set(false),
        deleted: ActiveValue::Set(false),
        created_at_ms: ActiveValue::Set(mappers::to_i64(plan.forked_at_ms)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(plan.forked_at_ms)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn insert_worktree<C: ConnectionTrait>(
    connection: &C,
    session_id: &str,
    worktree: &WorktreeRef,
    now_ms: u64,
) -> Result<(), StoreError> {
    entities::worktree::ActiveModel {
        session_id: ActiveValue::Set(session_id.to_owned()),
        branch: ActiveValue::Set(worktree.branch.clone()),
        base_branch: ActiveValue::Set(worktree.base_branch.clone()),
        path: ActiveValue::Set(worktree.path.clone()),
        created_at_ms: ActiveValue::Set(mappers::to_i64(now_ms)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn copy_messages<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
) -> Result<Option<String>, StoreError> {
    let mut previous_id: Option<String> = None;
    for message in &plan.messages {
        let message_id = new_id();
        entities::message::ActiveModel {
            id: ActiveValue::Set(message_id.clone()),
            session_id: ActiveValue::Set(plan.target_session_id.clone()),
            parent_id: ActiveValue::Set(previous_id.clone()),
            role: ActiveValue::Set(mappers::message_role_to_str(message.role).to_owned()),
            content_json: ActiveValue::Set(serde_json::to_string(&message.content)?),
            attachments_json: ActiveValue::Set(serde_json::to_string(&message.attachments)?),
            created_at_ms: ActiveValue::Set(mappers::to_i64(message.created_at_ms)),
            tool_calls_json: ActiveValue::Set(serde_json::to_string(&message.tool_calls)?),
            reasoning_json: ActiveValue::Set(serde_json::to_string(&message.reasoning)?),
            tool_call_id: ActiveValue::Set(message.tool_call_id.clone()),
        }
        .insert(connection)
        .await?;
        let node = MessageNode {
            id: message_id.clone(),
            session_id: plan.target_session_id.clone(),
            parent_id: previous_id.clone(),
            role: message.role,
            content: message.content.clone(),
            attachments: message.attachments.clone(),
            reasoning: message.reasoning.clone(),
            tool_calls: message.tool_calls.clone(),
            tool_call_id: message.tool_call_id.clone(),
            created_at_ms: message.created_at_ms,
        };
        super::session_log::append_message_log(connection, &node, message.created_at_ms).await?;
        previous_id = Some(message_id);
    }
    Ok(previous_id)
}

async fn insert_timeline<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
    head_message_id: Option<&str>,
) -> Result<(), StoreError> {
    entities::session_timeline::ActiveModel {
        session_id: ActiveValue::Set(plan.target_session_id.clone()),
        head_message_id: ActiveValue::Set(head_message_id.map(str::to_owned)),
        updated_at_ms: ActiveValue::Set(mappers::to_i64(plan.forked_at_ms)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn insert_todos<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
) -> Result<(), StoreError> {
    for (position, item) in plan.todos.iter().enumerate() {
        let position = i32::try_from(position)
            .map_err(|_| StoreError::InvalidData("待办事项数量超过上限".to_owned()))?;
        let status = match item.status {
            TodoStatus::Pending => "pending",
            TodoStatus::InProgress => "in_progress",
            TodoStatus::Completed => "completed",
        };
        entities::session_todo::ActiveModel {
            session_id: ActiveValue::Set(plan.target_session_id.clone()),
            position: ActiveValue::Set(position),
            content: ActiveValue::Set(item.content.clone()),
            status: ActiveValue::Set(status.to_owned()),
            active_form: ActiveValue::Set(item.active_form.clone()),
            updated_at_ms: ActiveValue::Set(mappers::to_i64(plan.forked_at_ms)),
        }
        .insert(connection)
        .await?;
    }
    Ok(())
}

async fn insert_fork_base_checkpoint<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
    anchor_message_id: Option<&str>,
) -> Result<(), StoreError> {
    let checkpoint = &plan.checkpoint;
    entities::session_checkpoint::ActiveModel {
        id: ActiveValue::Set(new_id()),
        session_id: ActiveValue::Set(plan.target_session_id.clone()),
        ordinal: ActiveValue::Set(1),
        kind: ActiveValue::Set(oc_protocol::CheckpointKind::ForkBase.as_str().to_owned()),
        label: ActiveValue::Set(None),
        run_id: ActiveValue::Set(None),
        turn_id: ActiveValue::Set(None),
        anchor_message_id: ActiveValue::Set(anchor_message_id.map(str::to_owned)),
        workspace_backend: ActiveValue::Set(checkpoint.workspace_backend.clone()),
        workspace_ref: ActiveValue::Set(checkpoint.workspace_ref.clone()),
        workspace_status: ActiveValue::Set(checkpoint.workspace_status.as_str().to_owned()),
        file_count: ActiveValue::Set(mappers::to_i64(checkpoint.file_count)),
        total_bytes: ActiveValue::Set(mappers::to_i64(checkpoint.total_bytes)),
        todos_json: ActiveValue::Set(checkpoint.todos_json.clone()),
        origin_checkpoint_id: ActiveValue::Set(checkpoint.origin_checkpoint_id.clone()),
        created_at_ms: ActiveValue::Set(mappers::to_i64(checkpoint.created_at_ms)),
    }
    .insert(connection)
    .await?;
    Ok(())
}

async fn append_session_created_event<C: ConnectionTrait>(
    connection: &C,
    plan: &ForkSessionPlan,
) -> Result<(), StoreError> {
    let payload = json!({
        event_payload::TITLE: plan.title.clone(),
        event_payload::CWD: plan.cwd.clone(),
        event_payload::ADDITIONAL_DIRS: plan.additional_dirs.clone(),
        event_payload::MODE: plan.mode.clone(),
        event_payload::AGENT_PROFILE: plan.agent_profile.clone(),
        event_payload::FORKED_FROM_SESSION_ID: plan.source_session_id.clone(),
        event_payload::FORKED_FROM_MESSAGE_ID: plan.boundary_head_source_message_id.clone(),
        event_payload::FORK_BOUNDARY: plan.boundary_kind.clone(),
        event_payload::FORK_WORKSPACE_MODE: plan.workspace_mode.clone(),
    });
    append_event_in_connection(
        connection,
        &plan.target_session_id,
        EventKind::SessionCreated,
        payload,
        plan.forked_at_ms,
    )
    .await?;
    Ok(())
}
