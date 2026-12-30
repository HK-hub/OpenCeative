//! 会话检查点集成测试：自动/手动捕获、预览、选择性恢复、安全快照、Goal 暂停与启动恢复。

mod common;

use std::fs;
use std::sync::Arc;

use common::goal_support::{call_rpc, claim};
use common::harness_support::final_response;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::domain::repositories::{
    CheckpointRestoreDraft, CheckpointRestoreStatus, InboxDelivery, InboxEnqueue, InboxPriority,
};
use oc_core::harness::MockProvider;
use oc_protocol::{
    CheckpointCreateParams, CheckpointCreateResult, CheckpointDeleteParams, CheckpointDeleteResult,
    CheckpointKind, CheckpointListParams, CheckpointListResult, CheckpointPreview,
    CheckpointPreviewParams, CheckpointRestoreParams, CheckpointRestoreResult,
    CheckpointWorkspaceStatus, GoalSetParams, GoalStatus, JsonRpcErrorCode, TodoItem, TodoStatus,
    TurnStartParams, methods,
};

async fn turn_start(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    session_id: &str,
    epoch: u64,
    prompt: &str,
) {
    let response = call_rpc(
        service,
        state,
        id,
        methods::TURN_START,
        serde_json::to_value(TurnStartParams {
            session_id: session_id.to_owned(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            prompt: prompt.to_owned(),
            attachments: Vec::new(),
        })
        .expect("参数"),
    )
    .await;
    assert!(response.error.is_none(), "turn 失败：{:?}", response.error);
}

async fn create_checkpoint(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    session_id: &str,
    epoch: u64,
    label: &str,
) -> CheckpointCreateResult {
    let response = call_rpc(
        service,
        state,
        id,
        methods::SESSION_CHECKPOINT_CREATE,
        serde_json::to_value(CheckpointCreateParams {
            session_id: session_id.to_owned(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            label: Some(label.to_owned()),
        })
        .expect("参数"),
    )
    .await;
    assert!(
        response.error.is_none(),
        "创建检查点失败：{:?}",
        response.error
    );
    serde_json::from_value(response.result.expect("结果")).expect("解析")
}

#[tokio::test]
async fn checkpoint_restores_conversation_workspace_todos_and_redo() {
    let root = temp_root("oc-checkpoint-restore");
    let (repositories, session_id) = setup_session(&root).await;
    let session = repositories
        .sessions
        .get_session(&session_id)
        .await
        .expect("会话")
        .expect("存在");
    let workspace = std::path::PathBuf::from(&session.cwd);
    fs::write(workspace.join("note.txt"), "v1").expect("写初始文件");
    let initial_todos = vec![TodoItem {
        content: "初始待办".to_owned(),
        status: TodoStatus::Pending,
        active_form: None,
    }];
    repositories
        .todos
        .replace(&session_id, initial_todos.clone())
        .await
        .expect("初始待办");
    let provider = Arc::new(MockProvider::new(vec![
        final_response("第一轮回答"),
        final_response("第二轮回答"),
    ]));
    let service =
        CoreService::with_provider(repositories.clone(), TEST_AUTH_TOKEN, "test", provider)
            .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    turn_start(&service, &mut state, 1, &session_id, epoch, "第一轮").await;
    fs::write(workspace.join("note.txt"), "v2").expect("写 v2");
    let manual_one =
        create_checkpoint(&service, &mut state, 2, &session_id, epoch, "检查点一").await;
    assert_eq!(manual_one.checkpoint.kind, CheckpointKind::Manual);
    assert_eq!(manual_one.checkpoint.ordinal, 2);
    assert_eq!(
        manual_one.checkpoint.workspace_status,
        CheckpointWorkspaceStatus::Captured
    );
    turn_start(&service, &mut state, 3, &session_id, epoch, "第二轮").await;
    fs::write(workspace.join("note.txt"), "v3").expect("写 v3");
    let later_todos = vec![TodoItem {
        content: "之后待办".to_owned(),
        status: TodoStatus::Completed,
        active_form: None,
    }];
    repositories
        .todos
        .replace(&session_id, later_todos.clone())
        .await
        .expect("更新待办");
    let manual_two =
        create_checkpoint(&service, &mut state, 4, &session_id, epoch, "检查点二").await;
    assert_eq!(manual_two.checkpoint.ordinal, 4);
    let listed = call_rpc(
        &service,
        &mut state,
        5,
        methods::SESSION_CHECKPOINT_LIST,
        serde_json::to_value(CheckpointListParams {
            session_id: session_id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let listed: CheckpointListResult =
        serde_json::from_value(listed.result.expect("结果")).expect("解析");
    assert_eq!(listed.checkpoints.len(), 4);
    assert_eq!(listed.checkpoints[0].label.as_deref(), Some("检查点二"));
    assert_eq!(listed.checkpoints[3].kind, CheckpointKind::AutoTurn);
    let preview = call_rpc(
        &service,
        &mut state,
        6,
        methods::SESSION_CHECKPOINT_PREVIEW,
        serde_json::to_value(CheckpointPreviewParams {
            session_id: session_id.clone(),
            checkpoint_id: manual_one.checkpoint.id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let preview: CheckpointPreview =
        serde_json::from_value(preview.result.expect("结果")).expect("解析");
    assert_eq!(preview.messages_to_hide, 2);
    assert!(preview.workspace_available);
    assert_eq!(preview.files.len(), 1);
    assert_eq!(preview.files[0].path, "note.txt");
    assert!(preview.todos_changed);
    let restored = call_rpc(
        &service,
        &mut state,
        7,
        methods::SESSION_CHECKPOINT_RESTORE,
        serde_json::to_value(CheckpointRestoreParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: manual_one.checkpoint.id.clone(),
            restore_conversation: true,
            restore_workspace: true,
            restore_todos: true,
        })
        .expect("参数"),
    )
    .await;
    assert!(restored.error.is_none(), "恢复失败：{:?}", restored.error);
    let restored: CheckpointRestoreResult =
        serde_json::from_value(restored.result.expect("结果")).expect("解析");
    assert!(restored.safety_checkpoint_id.is_some());
    assert_eq!(restored.changed_files, 1);
    assert_eq!(restored.deleted_files, 0);
    assert_eq!(restored.skipped_files, 0);
    assert_eq!(
        restored.workspace_restore_status,
        Some(CheckpointWorkspaceStatus::Captured)
    );
    assert_eq!(
        fs::read_to_string(workspace.join("note.txt")).expect("读取文件"),
        "v2"
    );
    assert_eq!(
        repositories.todos.list(&session_id).await.expect("待办"),
        initial_todos
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    assert_eq!(messages.len(), 2);
    assert!(messages[0].content.contains("第一轮"));
    let safety = repositories
        .checkpoints
        .get(
            &session_id,
            restored.safety_checkpoint_id.as_deref().expect("安全快照"),
        )
        .await
        .expect("安全快照查询")
        .expect("安全快照存在");
    assert_eq!(safety.kind, CheckpointKind::SafetyRestore);
    assert_eq!(
        safety.origin_checkpoint_id.as_deref(),
        Some(manual_one.checkpoint.id.as_str())
    );
    let redo = call_rpc(
        &service,
        &mut state,
        8,
        methods::SESSION_CHECKPOINT_RESTORE,
        serde_json::to_value(CheckpointRestoreParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: manual_two.checkpoint.id.clone(),
            restore_conversation: true,
            restore_workspace: true,
            restore_todos: true,
        })
        .expect("参数"),
    )
    .await;
    assert!(redo.error.is_none(), "redo 失败：{:?}", redo.error);
    assert_eq!(
        fs::read_to_string(workspace.join("note.txt")).expect("读取文件"),
        "v3"
    );
    assert_eq!(
        repositories.todos.list(&session_id).await.expect("待办"),
        later_todos
    );
    assert_eq!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("redo 消息")
            .len(),
        4
    );
    let deleted = call_rpc(
        &service,
        &mut state,
        9,
        methods::SESSION_CHECKPOINT_DELETE,
        serde_json::to_value(CheckpointDeleteParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: manual_one.checkpoint.id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let deleted: CheckpointDeleteResult =
        serde_json::from_value(deleted.result.expect("结果")).expect("解析");
    assert!(deleted.deleted);
    let missing = call_rpc(
        &service,
        &mut state,
        10,
        methods::SESSION_CHECKPOINT_DELETE,
        serde_json::to_value(CheckpointDeleteParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: "missing".to_owned(),
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        missing.error.expect("不存在").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}

#[tokio::test]
async fn restore_conversation_conflicts_with_pending_inbox_and_pauses_active_goal() {
    let root = temp_root("oc-checkpoint-goal-inbox");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    let checkpoint = create_checkpoint(&service, &mut state, 1, &session_id, epoch, "基线").await;
    let goal = call_rpc(
        &service,
        &mut state,
        2,
        methods::GOAL_SET,
        serde_json::to_value(GoalSetParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            objective: "持续推进".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
        })
        .expect("参数"),
    )
    .await;
    assert!(goal.error.is_none(), "设置目标失败：{:?}", goal.error);
    let pending = repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "待处理".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("入队");
    let conflict = call_rpc(
        &service,
        &mut state,
        3,
        methods::SESSION_CHECKPOINT_RESTORE,
        serde_json::to_value(CheckpointRestoreParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: checkpoint.checkpoint.id.clone(),
            restore_conversation: true,
            restore_workspace: false,
            restore_todos: false,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        conflict.error.expect("pending inbox 冲突").code,
        JsonRpcErrorCode::CONFLICT
    );
    repositories
        .inbox
        .cancel(&session_id, &pending.item.id, 2)
        .await
        .expect("取消 pending");
    let restored = call_rpc(
        &service,
        &mut state,
        4,
        methods::SESSION_CHECKPOINT_RESTORE,
        serde_json::to_value(CheckpointRestoreParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            checkpoint_id: checkpoint.checkpoint.id.clone(),
            restore_conversation: true,
            restore_workspace: false,
            restore_todos: false,
        })
        .expect("参数"),
    )
    .await;
    assert!(restored.error.is_none(), "恢复失败：{:?}", restored.error);
    let goal = repositories
        .goals
        .get(&session_id)
        .await
        .expect("读取目标")
        .expect("目标存在");
    assert_eq!(goal.status, GoalStatus::Paused);
    assert_eq!(goal.last_reason.as_deref(), Some("checkpoint_restored"));
}

#[tokio::test]
async fn startup_marks_incomplete_checkpoint_restores_interrupted() {
    let root = temp_root("oc-checkpoint-recover");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .checkpoints
        .create_restore(CheckpointRestoreDraft {
            id: "restore-1".to_owned(),
            session_id,
            checkpoint_id: "cp-1".to_owned(),
            safety_checkpoint_id: None,
            restore_conversation: true,
            restore_workspace: true,
            restore_todos: true,
            previous_head_message_id: None,
            created_at_ms: 1,
        })
        .await
        .expect("创建恢复日志");
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    assert_eq!(service.recover_checkpoints().await.expect("恢复扫描"), 1);
    let record = repositories
        .checkpoints
        .get_restore("restore-1")
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(record.status, CheckpointRestoreStatus::Interrupted);
    assert_eq!(record.error_code.as_deref(), Some("interrupted"));
}
