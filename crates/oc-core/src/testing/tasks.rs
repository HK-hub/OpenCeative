//! 任务系统白盒测试：草稿校验、依赖存在性与状态流转。

use crate::harness::tasks::{
    TaskDraft, TaskError, TaskItem, TaskStatus, ensure_dependencies_exist, ensure_transition,
    validate_draft,
};

fn task(id: &str, status: TaskStatus, blocked_by: &[&str]) -> TaskItem {
    TaskItem {
        id: id.to_owned(),
        session_id: "s1".to_owned(),
        subject: format!("任务 {id}"),
        description: String::new(),
        status,
        blocked_by: blocked_by.iter().map(|value| (*value).to_owned()).collect(),
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

fn draft(subject: &str, blocked_by: &[&str]) -> TaskDraft {
    TaskDraft {
        subject: subject.to_owned(),
        description: String::new(),
        blocked_by: blocked_by.iter().map(|value| (*value).to_owned()).collect(),
    }
}

#[test]
fn validate_draft_rejects_empty_subject_and_duplicate_dependencies() {
    assert_eq!(
        validate_draft(&draft("  ", &[])),
        Err(TaskError::EmptySubject)
    );
    assert!(matches!(
        validate_draft(&draft("任务", &["a", "a"])),
        Err(TaskError::DuplicateDependency(_))
    ));
    assert!(validate_draft(&draft("任务", &["a", "b"])).is_ok());
}

#[test]
fn dependencies_must_exist_in_session_task_board() {
    let existing = vec![task("a", TaskStatus::Pending, &[])];
    assert!(ensure_dependencies_exist(&draft("新任务", &["a"]), &existing).is_ok());
    assert!(matches!(
        ensure_dependencies_exist(&draft("新任务", &["missing"]), &existing),
        Err(TaskError::UnknownDependency(_))
    ));
}

#[test]
fn blocked_task_cannot_start_until_dependencies_complete() {
    let tasks = vec![
        task("a", TaskStatus::InProgress, &[]),
        task("b", TaskStatus::Pending, &["a"]),
    ];
    let blocked = ensure_transition(&tasks[1], &tasks, TaskStatus::InProgress).unwrap_err();
    assert!(matches!(blocked, TaskError::Blocked { .. }));

    let mut done = tasks.clone();
    done[0].status = TaskStatus::Completed;
    assert!(ensure_transition(&done[1], &done, TaskStatus::InProgress).is_ok());
    assert!(ensure_transition(&done[1], &done, TaskStatus::Completed).is_ok());
}

#[test]
fn same_status_is_idempotent_and_pending_is_terminal() {
    let tasks = vec![task("a", TaskStatus::Pending, &[])];
    assert!(ensure_transition(&tasks[0], &tasks, TaskStatus::Pending).is_err());
    let running = task("a", TaskStatus::InProgress, &[]);
    assert!(
        ensure_transition(
            &running,
            std::slice::from_ref(&running),
            TaskStatus::InProgress
        )
        .is_ok()
    );
}
