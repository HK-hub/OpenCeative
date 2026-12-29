//! s18 Worktree 管理器契约测试：创建绑定、重复/非法名、删除保护、保留与重启持久化。

mod common;

use common::worktree_support::{
    create_task, create_worktree, setup_worktree_case, task_snapshot, worktree_path,
};
use oc_core::SqliteDatabase;
use oc_core::harness::tasks::{
    TaskClaimOutcome, TaskClaimRequest, TaskOwner, TaskStatus, TaskStatusOutcome, TaskUpdateRequest,
};
use oc_core::harness::worktree::{
    CreateWorktreeRequest, KeepWorktreeRequest, RemoveWorktreeRequest, WorktreeError,
    WorktreeStatus,
};

#[tokio::test]
async fn create_binds_pending_task_and_persists_across_reopen() {
    let case = setup_worktree_case("oc-wt-create").await;
    let task = create_task(&case, "认证重构").await;
    let record = create_worktree(&case, "auth-fix", Some(task.id.clone())).await;

    assert_eq!(record.name, "auth-fix");
    assert_eq!(record.status, WorktreeStatus::Active);
    assert_eq!(record.branch, "oc-wt/auth-fix");
    assert_eq!(record.base_branch, "HEAD");
    assert_eq!(record.base_commit, "fake-base-sha");
    assert_eq!(record.task_id.as_deref(), Some(task.id.as_str()));
    assert_eq!(
        record.path,
        worktree_path(&case.project_dir, "auth-fix")
            .to_string_lossy()
            .into_owned()
    );
    assert!(std::path::Path::new(&record.path).is_dir());

    let bound = task_snapshot(&case.repositories, &case.lead_session_id, &task.id).await;
    assert_eq!(bound.status, TaskStatus::Pending, "绑定不应改变任务状态");
    assert_eq!(bound.worktree.as_deref(), Some("auth-fix"));
    assert_eq!(bound.revision, task.revision + 1);

    let duplicate = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "auth-fix".to_owned(),
            task_id: None,
        })
        .await
        .expect_err("重复名称应拒绝");
    assert!(matches!(duplicate, WorktreeError::AlreadyExists(_)));

    let invalid = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "../escape".to_owned(),
            task_id: None,
        })
        .await
        .expect_err("非法名称应拒绝");
    assert!(matches!(invalid, WorktreeError::InvalidName(_)));

    let second = create_task(&case, "UI 重构").await;
    create_worktree(&case, "ui-fix", Some(second.id.clone())).await;
    let already_bound = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "another".to_owned(),
            task_id: Some(second.id.clone()),
        })
        .await
        .expect_err("已绑定任务应拒绝新 worktree");
    assert!(matches!(
        already_bound,
        WorktreeError::TaskAlreadyBound { .. }
    ));
    assert!(
        !worktree_path(&case.project_dir, "another").exists(),
        "绑定失败应回滚已创建的目录"
    );

    let missing_task = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "no-task".to_owned(),
            task_id: Some("missing-task".to_owned()),
        })
        .await
        .expect_err("任务不存在应拒绝");
    assert!(matches!(missing_task, WorktreeError::TaskNotFound(_)));

    let root = case.root.clone();
    let lead = case.lead_session_id.clone();
    drop(case);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重开数据库")
        .repositories();
    let persisted = reopened
        .worktrees
        .get_by_task(&task.id)
        .await
        .expect("查询 worktree")
        .expect("worktree 持久化");
    assert_eq!(persisted.name, "auth-fix");
    let persisted_task = reopened
        .tasks
        .get(&lead, &task.id)
        .await
        .expect("读取任务")
        .expect("任务存在");
    assert_eq!(persisted_task.worktree.as_deref(), Some("auth-fix"));
    assert_eq!(persisted_task.revision, 2);
}

#[tokio::test]
async fn remove_protects_dirty_and_in_use_and_clears_pending_binding() {
    let case = setup_worktree_case("oc-wt-remove").await;
    let task = create_task(&case, "任务A").await;
    create_worktree(&case, "wt-a", Some(task.id.clone())).await;

    case.git.set_changes(2, 1);
    let dirty = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "wt-a".to_owned(),
            discard_changes: false,
        })
        .await
        .expect_err("脏工作区默认应拒绝删除");
    assert!(matches!(
        dirty,
        WorktreeError::Dirty {
            files: 2,
            commits: 1,
            ..
        }
    ));

    let removed = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "wt-a".to_owned(),
            discard_changes: true,
        })
        .await
        .expect("discard_changes=true 应允许删除");
    assert_eq!(removed.status, WorktreeStatus::Removed);
    assert!(!std::path::Path::new(&removed.path).exists());
    let cleared = task_snapshot(&case.repositories, &case.lead_session_id, &task.id).await;
    assert_eq!(cleared.status, TaskStatus::Pending);
    assert!(
        cleared.worktree.is_none(),
        "删除 pending 任务绑定应清空 worktree"
    );
    assert_eq!(cleared.revision, task.revision + 2, "绑定与清除各递增一次");

    let removed_again = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "wt-a".to_owned(),
            discard_changes: true,
        })
        .await
        .expect_err("已删除记录应拒绝");
    assert!(matches!(removed_again, WorktreeError::AlreadyRemoved(_)));

    let recreated = create_worktree(&case, "wt-a", None).await;
    assert_eq!(recreated.status, WorktreeStatus::Active);
    assert!(std::path::Path::new(&recreated.path).is_dir());

    case.git.set_changes(0, 0);
    let task_b = create_task(&case, "任务B").await;
    let bound_b = create_worktree(&case, "wt-b", Some(task_b.id.clone())).await;
    assert_eq!(bound_b.task_id.as_deref(), Some(task_b.id.as_str()));
    let alice = TaskOwner::new("alice-session", Some("alice".to_owned()));
    let claimed = case
        .repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: case.lead_session_id.clone(),
            task_id: Some(task_b.id.clone()),
            owner: alice.clone(),
            expected_revision: Some(2),
        })
        .await
        .expect("认领任务");
    assert!(matches!(claimed, TaskClaimOutcome::Claimed(_)));

    let in_use = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "wt-b".to_owned(),
            discard_changes: true,
        })
        .await
        .expect_err("in_progress 任务应阻止删除");
    assert!(matches!(in_use, WorktreeError::InUse(_)));

    let completed = case
        .repositories
        .tasks
        .update_status(TaskUpdateRequest {
            board_session_id: case.lead_session_id.clone(),
            task_id: task_b.id.clone(),
            status: TaskStatus::Completed,
            actor: alice,
            expected_revision: 3,
        })
        .await
        .expect("完成任务");
    assert!(matches!(completed, TaskStatusOutcome::Updated(_)));
    let removed_b = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "wt-b".to_owned(),
            discard_changes: false,
        })
        .await
        .expect("完成后应可删除");
    assert_eq!(removed_b.status, WorktreeStatus::Removed);
    let history = task_snapshot(&case.repositories, &case.lead_session_id, &task_b.id).await;
    assert_eq!(history.status, TaskStatus::Completed);
    assert_eq!(
        history.worktree.as_deref(),
        Some("wt-b"),
        "完成任务保留历史绑定"
    );
}

#[tokio::test]
async fn keep_marks_worktree_and_list_returns_records() {
    let case = setup_worktree_case("oc-wt-keep").await;
    create_worktree(&case, "first", None).await;
    create_worktree(&case, "second", None).await;
    let kept = case
        .manager
        .keep(KeepWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "first".to_owned(),
        })
        .await
        .expect("保留 worktree");
    assert_eq!(kept.status, WorktreeStatus::Kept);

    let records = case
        .manager
        .list(&case.project_dir)
        .await
        .expect("列出 worktree");
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].name, "first");
    assert_eq!(records[0].status, WorktreeStatus::Kept);
    assert_eq!(records[1].name, "second");
    assert_eq!(records[1].status, WorktreeStatus::Active);

    let duplicate = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "first".to_owned(),
            task_id: None,
        })
        .await
        .expect_err("kept 记录仍占用名称");
    assert!(matches!(duplicate, WorktreeError::AlreadyExists(_)));

    case.git.set_changes(1, 0);
    let removed = case
        .manager
        .remove(RemoveWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "first".to_owned(),
            discard_changes: true,
        })
        .await
        .expect("kept 也允许显式删除");
    assert_eq!(removed.status, WorktreeStatus::Removed);
    let keep_removed = case
        .manager
        .keep(KeepWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "first".to_owned(),
        })
        .await
        .expect_err("已移除记录不能保留");
    assert!(matches!(keep_removed, WorktreeError::AlreadyRemoved(_)));
}

#[tokio::test]
async fn non_git_repository_is_reported() {
    let case = setup_worktree_case("oc-wt-not-git").await;
    case.git.set_repo_root(None);
    let error = case
        .manager
        .create(CreateWorktreeRequest {
            cwd: case.project_dir.clone(),
            board_session_id: case.lead_session_id.clone(),
            name: "demo".to_owned(),
            task_id: None,
        })
        .await
        .expect_err("非 Git 仓库应失败");
    assert!(matches!(error, WorktreeError::NotGitRepository(_)));
    assert!(case.git.created_requests().is_empty());
}
