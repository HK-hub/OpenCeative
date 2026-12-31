//! 任务与 worktree 工具的副作用前 Hook 阻断测试。

mod common;

use std::sync::Arc;

use common::subagent_support::tool_context;
use common::worktree_support::setup_worktree_case;
use oc_core::harness::tasks::{TaskClaimRequest, TaskOwner, TaskStatus};
use oc_core::harness::tools::{
    CreateWorktreeTool, RemoveWorktreeTool, TaskCreateTool, TaskUpdateTool,
};
use oc_core::harness::worktree::WorktreeStatus;
use oc_core::harness::{HarnessSettings, HookEvent, HookRegistry, RecordingHook, Tool, ToolError};
use serde_json::json;

fn blocking_hooks(event: HookEvent) -> Arc<HookRegistry> {
    let hooks = Arc::new(HookRegistry::empty());
    hooks.register(Arc::new(RecordingHook::new(
        "block-surface",
        Some(event),
        "测试阻断",
    )));
    hooks
}

#[tokio::test]
async fn task_create_hook_blocks_side_effect() {
    let case = setup_worktree_case("oc-hook-task-create").await;
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::new(HarnessSettings::default()),
    );
    let context = context.with_hooks(blocking_hooks(HookEvent::TaskCreated));
    let tool = TaskCreateTool::new(case.repositories.tasks.clone());
    let error = tool
        .execute(&context, json!({"subject": "被阻断的任务"}))
        .await
        .expect_err("TaskCreated 阻断后不得创建任务");
    assert!(matches!(error, ToolError::HookBlocked(_)));
    assert!(
        case.repositories
            .tasks
            .list(&case.lead_session_id)
            .await
            .expect("读取任务")
            .is_empty()
    );
}

#[tokio::test]
async fn task_completed_hook_blocks_status_change() {
    let case = setup_worktree_case("oc-hook-task-complete").await;
    let task = case
        .repositories
        .tasks
        .create(
            &case.lead_session_id,
            oc_core::harness::tasks::TaskDraft {
                subject: "待完成任务".to_owned(),
                description: "desc".to_owned(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务");
    let claimed = case
        .repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: case.lead_session_id.clone(),
            task_id: Some(task.id.clone()),
            owner: TaskOwner::new(case.lead_session_id.clone(), None),
            expected_revision: Some(1),
        })
        .await
        .expect("认领任务");
    let oc_core::harness::tasks::TaskClaimOutcome::Claimed(claimed) = claimed else {
        panic!("任务应认领成功");
    };
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::new(HarnessSettings::default()),
    );
    let context = context.with_hooks(blocking_hooks(HookEvent::TaskCompleted));
    let tool = TaskUpdateTool::new(case.repositories.tasks.clone());
    let error = tool
        .execute(
            &context,
            json!({
                "id": task.id,
                "status": "completed",
                "expected_revision": claimed.revision
            }),
        )
        .await
        .expect_err("TaskCompleted 阻断后不得完成任务");
    assert!(matches!(error, ToolError::HookBlocked(_)));
    let stored = case
        .repositories
        .tasks
        .get(&case.lead_session_id, &task.id)
        .await
        .expect("读取任务")
        .expect("任务存在");
    assert_eq!(stored.status, TaskStatus::InProgress);
}

#[tokio::test]
async fn worktree_hooks_block_create_and_remove() {
    let case = setup_worktree_case("oc-hook-worktree").await;
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::new(HarnessSettings::default()),
    );
    let create = CreateWorktreeTool::new(&case.manager);
    let blocked_create_context = context
        .clone()
        .with_hooks(blocking_hooks(HookEvent::WorktreeCreate));
    let error = create
        .execute(&blocked_create_context, json!({"name": "blocked-create"}))
        .await
        .expect_err("WorktreeCreate 阻断后不得创建");
    assert!(matches!(error, ToolError::HookBlocked(_)));
    assert!(case.git.created_requests().is_empty());

    let created = create
        .execute(&context, json!({"name": "to-remove"}))
        .await
        .expect("创建 worktree");
    assert!(!created.is_error, "{}", created.content);
    let remove = RemoveWorktreeTool::new(&case.manager);
    let blocked_remove_context = context
        .clone()
        .with_hooks(blocking_hooks(HookEvent::WorktreeRemove));
    let error = remove
        .execute(
            &blocked_remove_context,
            json!({"name": "to-remove", "discard_changes": true}),
        )
        .await
        .expect_err("WorktreeRemove 阻断后不得删除");
    assert!(matches!(error, ToolError::HookBlocked(_)));
    assert!(case.git.removed_requests().is_empty());
    let repo_root = case.project_dir.to_string_lossy().into_owned();
    let record = case
        .repositories
        .worktrees
        .get(&repo_root, "to-remove")
        .await
        .expect("查询 worktree")
        .expect("记录存在");
    assert_eq!(record.status, WorktreeStatus::Active);
}
