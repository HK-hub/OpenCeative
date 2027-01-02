//! 事件溯源会话日志测试：追加日志、derive_messages 投影、头回退重放、重建与分叉。

mod common;

use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::domain::repositories::{ForkCheckpointPlan, ForkMessageCopy, ForkSessionPlan};
use oc_core::domain::session_log::{HEAD_MESSAGE_ID_KEY, SessionLogKind, derive_messages};
use oc_protocol::{CheckpointWorkspaceStatus, MessageNode, MessageRole};
use serde_json::json;

fn draft(session_id: &str, role: MessageRole, content: &str) -> MessageDraft {
    MessageDraft::text(session_id, role, content)
}

#[tokio::test]
async fn append_log_matches_message_projection() {
    let root = temp_root("oc-session-log-basic");
    let (repositories, session_id) = setup_session(&root).await;
    let messages = vec![
        repositories
            .messages
            .append_message(draft(&session_id, MessageRole::User, "你好"))
            .await
            .expect("消息一"),
        repositories
            .messages
            .append_message(draft(&session_id, MessageRole::Assistant, "世界"))
            .await
            .expect("消息二"),
        repositories
            .messages
            .append_message(draft(&session_id, MessageRole::User, "继续"))
            .await
            .expect("消息三"),
    ];
    let entries = repositories
        .session_log
        .list_entries(&session_id)
        .await
        .expect("日志条目");
    assert_eq!(entries.len(), messages.len());
    for (index, entry) in entries.iter().enumerate() {
        assert_eq!(entry.seq, (index + 1) as u64, "日志序号必须连续递增");
        assert_eq!(entry.kind, SessionLogKind::MessageAppended);
    }
    let derived = repositories
        .session_log
        .derive_messages(&session_id)
        .await
        .expect("派生消息");
    let projected = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("投影消息");
    assert_eq!(derived, projected, "日志派生必须与消息投影一致");
    assert_eq!(derived, messages);
    assert!(
        repositories
            .session_log
            .verify_projection(&session_id)
            .await
            .expect("校验投影")
    );
}

#[tokio::test]
async fn head_change_replays_and_rebuild_reconstructs_projection() {
    let root = temp_root("oc-session-log-restore");
    let (repositories, session_id) = setup_session(&root).await;
    let first = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::User, "一"))
        .await
        .expect("消息一");
    let _second = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::Assistant, "二"))
        .await
        .expect("消息二");
    let _third = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::User, "三"))
        .await
        .expect("消息三");
    repositories
        .messages
        .set_active_head(&session_id, Some(&first.id), 2_000)
        .await
        .expect("回退活动头");
    let after_restore = repositories
        .session_log
        .derive_messages(&session_id)
        .await
        .expect("派生回退后消息");
    assert_eq!(after_restore, vec![first.clone()], "头回退后只保留祖先链");
    let entries = repositories
        .session_log
        .list_entries(&session_id)
        .await
        .expect("日志条目");
    let head_entry = entries.last().expect("头变更日志");
    assert_eq!(head_entry.kind, SessionLogKind::HeadChanged);
    assert_eq!(
        head_entry.payload.get(HEAD_MESSAGE_ID_KEY),
        Some(&json!(first.id))
    );
    // 回退后继续追加：新消息父链应指向回退头。
    let fourth = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::Assistant, "四"))
        .await
        .expect("消息四");
    let derived = repositories
        .session_log
        .derive_messages(&session_id)
        .await
        .expect("派生消息");
    assert_eq!(derived, vec![first.clone(), fourth.clone()]);
    assert!(
        repositories
            .session_log
            .verify_projection(&session_id)
            .await
            .expect("校验投影")
    );
    // 从日志重建投影并校验。
    let rebuilt = repositories
        .session_log
        .rebuild_messages(&session_id)
        .await
        .expect("重建投影");
    assert_eq!(rebuilt, derived);
    assert!(
        repositories
            .session_log
            .verify_projection(&session_id)
            .await
            .expect("重建后校验")
    );
    assert_eq!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("重建后消息"),
        derived
    );
    // 空对话回退：派生为空且重建后投影为空。
    repositories
        .messages
        .set_active_head(&session_id, None, 3_000)
        .await
        .expect("清空活动头");
    assert!(
        repositories
            .session_log
            .derive_messages(&session_id)
            .await
            .expect("派生空对话")
            .is_empty()
    );
    repositories
        .session_log
        .rebuild_messages(&session_id)
        .await
        .expect("重建空对话");
    assert!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("空对话消息")
            .is_empty()
    );
}

fn fork_copy(message: &MessageNode) -> ForkMessageCopy {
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

#[tokio::test]
async fn fork_messages_are_logged_and_derivable() {
    let root = temp_root("oc-session-log-fork");
    let (repositories, session_id) = setup_session(&root).await;
    let first = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::User, "分叉一"))
        .await
        .expect("消息一");
    let second = repositories
        .messages
        .append_message(draft(&session_id, MessageRole::Assistant, "分叉二"))
        .await
        .expect("消息二");
    let source = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("读取源会话")
        .expect("源会话存在");
    let target_id = "forked-session-log";
    let plan = ForkSessionPlan {
        target_session_id: target_id.to_owned(),
        source_session_id: source.id.clone(),
        project_id: source.project_id.clone(),
        title: "分叉日志".to_owned(),
        mode: source.mode.clone(),
        agent_profile: None,
        cwd: source.cwd.clone(),
        additional_dirs: Vec::new(),
        worktree: None,
        messages: vec![fork_copy(&first), fork_copy(&second)],
        boundary_head_source_message_id: Some(second.id.clone()),
        boundary_kind: "end".to_owned(),
        workspace_mode: "shared".to_owned(),
        todos: Vec::new(),
        checkpoint: ForkCheckpointPlan {
            workspace_backend: None,
            workspace_ref: None,
            workspace_status: CheckpointWorkspaceStatus::Unsupported,
            file_count: 0,
            total_bytes: 0,
            todos_json: "[]".to_owned(),
            origin_checkpoint_id: None,
            created_at_ms: 2_000,
        },
        forked_at_ms: 2_000,
    };
    repositories
        .sessions
        .fork_session(plan)
        .await
        .expect("分叉会话");
    let derived = repositories
        .session_log
        .derive_messages(target_id)
        .await
        .expect("分叉日志派生");
    assert_eq!(derived.len(), 2);
    assert_eq!(derived[0].content, "分叉一");
    assert_eq!(derived[1].content, "分叉二");
    let projected = repositories
        .messages
        .list_messages(target_id)
        .await
        .expect("分叉投影");
    assert_eq!(derived, projected);
    assert!(
        repositories
            .session_log
            .verify_projection(target_id)
            .await
            .expect("校验分叉投影")
    );
}

#[test]
fn derive_messages_rejects_malformed_and_cyclic_logs() {
    let mut message = MessageNode {
        id: "a".to_owned(),
        session_id: "s".to_owned(),
        parent_id: Some("b".to_owned()),
        role: MessageRole::User,
        content: "x".to_owned(),
        attachments: Vec::new(),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 1,
    };
    let cycle = vec![
        oc_core::domain::session_log::SessionLogEntry {
            seq: 1,
            kind: SessionLogKind::MessageAppended,
            payload: json!(message),
            created_at_ms: 1,
        },
        oc_core::domain::session_log::SessionLogEntry {
            seq: 2,
            kind: SessionLogKind::MessageAppended,
            payload: json!({
                "id": "b", "session_id": "s", "parent_id": "a",
                "role": "user", "content": "y", "attachments": [],
                "reasoning": [], "tool_calls": [], "tool_call_id": null,
                "created_at_ms": 2
            }),
            created_at_ms: 2,
        },
    ];
    assert!(derive_messages("s", &cycle).is_err(), "成环日志必须拒绝");
    message.parent_id = Some("missing".to_owned());
    let missing = vec![oc_core::domain::session_log::SessionLogEntry {
        seq: 1,
        kind: SessionLogKind::MessageAppended,
        payload: json!(message),
        created_at_ms: 1,
    }];
    assert!(derive_messages("s", &missing).is_err(), "缺失父链必须拒绝");
}
