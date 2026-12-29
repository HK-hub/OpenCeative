//! 任务系统白盒测试：草稿校验、依赖判定与认领/流转纯规则。

use crate::harness::tasks::{
    ClaimRejection, TaskDraft, TaskError, TaskItem, TaskOwner, TaskStatus, TransitionRejection,
    check_claim, ensure_dependencies_exist, is_claimable, missing_dependencies, plan_transition,
    validate_draft,
};

fn owner(id: &str) -> TaskOwner {
    TaskOwner::new(id, Some(id.to_owned()))
}

fn task(id: &str, status: TaskStatus, blocked_by: &[&str]) -> TaskItem {
    TaskItem {
        id: id.to_owned(),
        session_id: "s1".to_owned(),
        subject: format!("任务 {id}"),
        description: String::new(),
        status,
        owner: None,
        worktree: None,
        blocked_by: blocked_by.iter().map(|value| (*value).to_owned()).collect(),
        revision: 1,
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
fn claimability_requires_pending_unowned_and_unblocked() {
    let tasks = vec![
        task("a", TaskStatus::InProgress, &[]),
        task("b", TaskStatus::Pending, &["a"]),
        task("c", TaskStatus::Pending, &[]),
    ];
    assert_eq!(
        missing_dependencies(&tasks[1], &tasks),
        vec!["a".to_owned()]
    );
    assert!(!is_claimable(&tasks[1], &tasks), "依赖未完成不可认领");
    assert!(is_claimable(&tasks[2], &tasks), "无依赖 pending 任务可认领");

    let mut done = tasks.clone();
    done[0].status = TaskStatus::Completed;
    assert!(is_claimable(&done[1], &done), "依赖完成后任务可认领");

    let mut owned = tasks.clone();
    owned[2].owner = Some(owner("alice"));
    assert!(!is_claimable(&owned[2], &owned), "已有 owner 不可自动认领");
}

#[test]
fn check_claim_rejects_revision_owner_dependency_and_busy() {
    let alice = owner("alice");
    let mut tasks = vec![task("a", TaskStatus::Pending, &[])];
    assert!(matches!(
        check_claim(&tasks[0], &tasks, &alice, Some(2)),
        Err(ClaimRejection::RevisionConflict {
            expected: 2,
            actual: 1
        })
    ));
    assert!(check_claim(&tasks[0], &tasks, &alice, Some(1)).is_ok());

    tasks.push(task("blocked", TaskStatus::Pending, &["missing"]));
    assert!(matches!(
        check_claim(&tasks[1], &tasks, &alice, None),
        Err(ClaimRejection::Blocked { .. })
    ));

    tasks[0].owner = Some(owner("bob"));
    assert!(matches!(
        check_claim(&tasks[0], &tasks, &alice, None),
        Err(ClaimRejection::AlreadyOwned { .. })
    ));

    let mut busy = vec![
        task("running", TaskStatus::InProgress, &[]),
        task("next", TaskStatus::Pending, &[]),
    ];
    busy[0].owner = Some(alice.clone());
    assert!(matches!(
        check_claim(&busy[1], &busy, &alice, None),
        Err(ClaimRejection::OwnerBusy)
    ));
}

#[test]
fn transition_plan_enforces_authority_dependencies_and_revision() {
    let mut running = task("a", TaskStatus::InProgress, &[]);
    running.owner = Some(owner("alice"));
    let tasks = vec![running];

    assert!(matches!(
        plan_transition(
            &tasks[0],
            &tasks,
            TaskStatus::Completed,
            &owner("bob"),
            false,
            1
        ),
        Err(TransitionRejection::NotOwner)
    ));
    let completed = plan_transition(
        &tasks[0],
        &tasks,
        TaskStatus::Completed,
        &owner("alice"),
        false,
        1,
    )
    .expect("owner 可完成任务");
    assert_eq!(completed.status, TaskStatus::Completed);
    assert_eq!(
        completed
            .owner
            .as_ref()
            .map(|owner| owner.session_id.as_str()),
        Some("alice")
    );

    let released = plan_transition(
        &tasks[0],
        &tasks,
        TaskStatus::Pending,
        &owner("lead"),
        true,
        1,
    )
    .expect("lead 可释放任务");
    assert_eq!(released.status, TaskStatus::Pending);
    assert!(released.owner.is_none());

    let pending = vec![task("b", TaskStatus::Pending, &[])];
    assert!(matches!(
        plan_transition(
            &pending[0],
            &pending,
            TaskStatus::Completed,
            &owner("lead"),
            true,
            1
        ),
        Err(TransitionRejection::InvalidTransition { .. })
    ));
    assert!(matches!(
        plan_transition(
            &pending[0],
            &pending,
            TaskStatus::InProgress,
            &owner("lead"),
            true,
            2
        ),
        Err(TransitionRejection::RevisionConflict { .. })
    ));

    let blocked = vec![
        task("dep", TaskStatus::Pending, &[]),
        task("child", TaskStatus::Pending, &["dep"]),
    ];
    assert!(matches!(
        plan_transition(
            &blocked[1],
            &blocked,
            TaskStatus::InProgress,
            &owner("alice"),
            false,
            1
        ),
        Err(TransitionRejection::Blocked { .. })
    ));
}
