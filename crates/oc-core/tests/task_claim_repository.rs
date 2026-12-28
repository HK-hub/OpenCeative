//! s17 任务认领仓储契约测试：原子认领、CAS 冲突、owner 约束、释放与重启持久化。

mod common;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::SqliteDatabase;
use oc_core::harness::{
    TaskClaimOutcome, TaskClaimRequest, TaskDraft, TaskOwner, TaskStatus, TaskStatusOutcome,
    TaskUpdateRequest,
};

fn owner(session_id: &str, name: &str) -> TaskOwner {
    TaskOwner::new(session_id, Some(name.to_owned()))
}

async fn create_task(
    repositories: &Repositories,
    board: &str,
    subject: &str,
    blocked_by: Vec<String>,
) -> String {
    repositories
        .tasks
        .create(
            board,
            TaskDraft {
                subject: subject.to_owned(),
                description: format!("desc:{subject}"),
                blocked_by,
            },
        )
        .await
        .expect("创建任务")
        .id
}

async fn claim(
    repositories: &Repositories,
    board: &str,
    task_id: Option<&str>,
    who: &TaskOwner,
    expected_revision: Option<u64>,
) -> TaskClaimOutcome {
    repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: board.to_owned(),
            task_id: task_id.map(str::to_owned),
            owner: who.clone(),
            expected_revision,
        })
        .await
        .expect("认领查询")
}

async fn update(
    repositories: &Repositories,
    board: &str,
    task_id: &str,
    status: TaskStatus,
    actor: &TaskOwner,
    expected_revision: u64,
) -> TaskStatusOutcome {
    repositories
        .tasks
        .update_status(TaskUpdateRequest {
            board_session_id: board.to_owned(),
            task_id: task_id.to_owned(),
            status,
            actor: actor.clone(),
            expected_revision,
        })
        .await
        .expect("更新查询")
}

#[tokio::test]
async fn claim_sets_owner_and_revision_and_rejects_conflicts() {
    let root = temp_root("oc-task-claim-basic");
    let (repositories, board) = setup_session(&root).await;
    let task_id = create_task(&repositories, &board, "任务A", Vec::new()).await;
    let alice = owner("alice-session", "alice");
    let bob = owner("bob-session", "bob");

    let conflict = claim(&repositories, &board, Some(&task_id), &alice, Some(2)).await;
    assert!(matches!(
        conflict,
        TaskClaimOutcome::RevisionConflict { current } if current.revision == 1
    ));

    let TaskClaimOutcome::Claimed(claimed) =
        claim(&repositories, &board, Some(&task_id), &alice, Some(1)).await
    else {
        panic!("首次认领应成功");
    };
    assert_eq!(claimed.status, TaskStatus::InProgress);
    assert_eq!(claimed.revision, 2);
    assert_eq!(claimed.owner.as_ref().map(TaskOwner::label), Some("alice"));
    assert!(claimed.updated_at_ms >= claimed.created_at_ms);

    let owned = claim(&repositories, &board, Some(&task_id), &bob, None).await;
    assert!(matches!(owned, TaskClaimOutcome::AlreadyOwned { .. }));
    let not_pending = claim(&repositories, &board, Some(&task_id), &alice, None).await;
    assert!(matches!(not_pending, TaskClaimOutcome::NotPending { .. }));
    assert_eq!(
        claim(&repositories, &board, Some("missing-task"), &alice, None).await,
        TaskClaimOutcome::NotFound
    );
}

#[tokio::test]
async fn claim_next_skips_blocked_and_owned_and_respects_busy() {
    let root = temp_root("oc-task-claim-next");
    let (repositories, board) = setup_session(&root).await;
    let first = create_task(&repositories, &board, "第一步", Vec::new()).await;
    let second = create_task(&repositories, &board, "第二步", vec![first.clone()]).await;
    let third = create_task(&repositories, &board, "独立任务", Vec::new()).await;
    let alice = owner("alice-session", "alice");
    let bob = owner("bob-session", "bob");

    let TaskClaimOutcome::Claimed(first_claimed) =
        claim(&repositories, &board, None, &bob, None).await
    else {
        panic!("bob 应认领最早可执行任务");
    };
    assert_eq!(first_claimed.id, first);
    assert_eq!(first_claimed.revision, 2);

    let busy = claim(&repositories, &board, None, &bob, None).await;
    assert!(matches!(busy, TaskClaimOutcome::OwnerBusy { .. }));

    let TaskClaimOutcome::Claimed(third_claimed) =
        claim(&repositories, &board, None, &alice, None).await
    else {
        panic!("alice 应跳过已认领与阻塞任务认领独立任务");
    };
    assert_eq!(third_claimed.id, third);
    assert_eq!(third_claimed.revision, 2);

    let everyone_busy_carol = owner("carol-session", "carol");
    assert_eq!(
        claim(&repositories, &board, None, &everyone_busy_carol, None).await,
        TaskClaimOutcome::NoAvailableTask
    );

    let TaskStatusOutcome::Updated(_) = update(
        &repositories,
        &board,
        &first,
        TaskStatus::Completed,
        &bob,
        2,
    )
    .await
    else {
        panic!("bob 应能完成第一步");
    };
    let TaskClaimOutcome::Claimed(second_claimed) =
        claim(&repositories, &board, None, &bob, None).await
    else {
        panic!("依赖完成后 bob 应能认领第二步");
    };
    assert_eq!(second_claimed.id, second);
    assert_eq!(second_claimed.revision, 2);
    assert_eq!(
        second_claimed.owner.as_ref().map(TaskOwner::label),
        Some("bob")
    );
}

#[tokio::test]
async fn concurrent_claim_next_assigns_each_task_once() {
    let root = temp_root("oc-task-claim-concurrent");
    let (repositories, board) = setup_session(&root).await;
    let mut task_ids = Vec::new();
    for index in 0..6 {
        task_ids.push(
            create_task(
                &repositories,
                &board,
                &format!("并发任务-{index}"),
                Vec::new(),
            )
            .await,
        );
    }
    let futures = (0..6).map(|index| {
        let repositories = repositories.clone();
        let board = board.clone();
        async move {
            repositories
                .tasks
                .claim(TaskClaimRequest {
                    board_session_id: board,
                    task_id: None,
                    owner: TaskOwner::new(format!("agent-{index}"), Some(format!("agent-{index}"))),
                    expected_revision: None,
                })
                .await
                .expect("并发认领查询")
        }
    });
    let outcomes = futures_util::future::join_all(futures).await;
    let mut claimed_ids = std::collections::BTreeSet::new();
    let mut claimed_owners = std::collections::BTreeSet::new();
    for outcome in outcomes {
        let TaskClaimOutcome::Claimed(task) = outcome else {
            panic!("并发认领应全部成功：{outcome:?}");
        };
        assert!(claimed_ids.insert(task.id.clone()), "同一任务被重复认领");
        assert!(
            claimed_owners.insert(
                task.owner
                    .as_ref()
                    .map(|owner| owner.label().to_owned())
                    .unwrap_or_default()
            ),
            "同一 owner 认领了多个任务"
        );
    }
    assert_eq!(claimed_ids.len(), 6);
    let tasks = repositories.tasks.list(&board).await.expect("列举");
    assert_eq!(tasks.len(), 6);
    assert!(
        tasks
            .iter()
            .all(|task| task.status == TaskStatus::InProgress && task.revision == 2)
    );
    assert_eq!(
        tasks
            .iter()
            .map(|task| task.id.clone())
            .collect::<std::collections::BTreeSet<_>>(),
        task_ids.into_iter().collect()
    );
}

#[tokio::test]
async fn update_status_enforces_owner_lead_and_revision_cas() {
    let root = temp_root("oc-task-update-cas");
    let (repositories, board) = setup_session(&root).await;
    let task_id = create_task(&repositories, &board, "状态流转", Vec::new()).await;
    let alice = owner("alice-session", "alice");
    let bob = owner("bob-session", "bob");
    let lead = owner(&board, "lead");

    assert!(matches!(
        update(
            &repositories,
            &board,
            &task_id,
            TaskStatus::Completed,
            &lead,
            1
        )
        .await,
        TaskStatusOutcome::InvalidTransition { .. }
    ));
    assert!(matches!(
        update(
            &repositories,
            &board,
            &task_id,
            TaskStatus::InProgress,
            &alice,
            2
        )
        .await,
        TaskStatusOutcome::RevisionConflict { .. }
    ));

    let TaskClaimOutcome::Claimed(_) =
        claim(&repositories, &board, Some(&task_id), &alice, Some(1)).await
    else {
        panic!("alice 应认领成功");
    };
    assert!(matches!(
        update(
            &repositories,
            &board,
            &task_id,
            TaskStatus::Completed,
            &bob,
            2
        )
        .await,
        TaskStatusOutcome::NotOwner { .. }
    ));
    assert!(matches!(
        update(
            &repositories,
            &board,
            &task_id,
            TaskStatus::Completed,
            &alice,
            1
        )
        .await,
        TaskStatusOutcome::RevisionConflict { .. }
    ));
    let TaskStatusOutcome::Updated(completed) = update(
        &repositories,
        &board,
        &task_id,
        TaskStatus::Completed,
        &alice,
        2,
    )
    .await
    else {
        panic!("owner 应能完成任务");
    };
    assert_eq!(completed.status, TaskStatus::Completed);
    assert_eq!(completed.revision, 3);
    assert_eq!(
        completed.owner.as_ref().map(TaskOwner::label),
        Some("alice")
    );

    let TaskStatusOutcome::Updated(reopened) = update(
        &repositories,
        &board,
        &task_id,
        TaskStatus::Pending,
        &lead,
        3,
    )
    .await
    else {
        panic!("lead 应能重开任务");
    };
    assert_eq!(reopened.status, TaskStatus::Pending);
    assert_eq!(reopened.revision, 4);
    assert!(reopened.owner.is_none());

    let TaskClaimOutcome::Claimed(_) =
        claim(&repositories, &board, Some(&task_id), &bob, Some(4)).await
    else {
        panic!("重开后 bob 应能认领");
    };
    assert!(matches!(
        update(
            &repositories,
            &board,
            &task_id,
            TaskStatus::Pending,
            &alice,
            5
        )
        .await,
        TaskStatusOutcome::NotOwner { .. }
    ));
    let TaskStatusOutcome::Updated(released) = update(
        &repositories,
        &board,
        &task_id,
        TaskStatus::Pending,
        &lead,
        5,
    )
    .await
    else {
        panic!("lead 应能释放任务");
    };
    assert_eq!(released.status, TaskStatus::Pending);
    assert!(released.owner.is_none());
    assert_eq!(released.revision, 6);
}

#[tokio::test]
async fn release_owned_by_is_persistent_and_only_touches_target_owner() {
    let root = temp_root("oc-task-release");
    let (repositories, board) = setup_session(&root).await;
    let first = create_task(&repositories, &board, "alice 的任务", Vec::new()).await;
    let second = create_task(&repositories, &board, "bob 的任务", Vec::new()).await;
    let alice = owner("alice-session", "alice");
    let bob = owner("bob-session", "bob");
    let _ = claim(&repositories, &board, Some(&first), &alice, Some(1)).await;
    let _ = claim(&repositories, &board, Some(&second), &bob, Some(1)).await;

    let released = repositories
        .tasks
        .release_owned_by(&board, "alice-session")
        .await
        .expect("释放 alice 任务");
    assert_eq!(released, 1);
    assert_eq!(
        repositories
            .tasks
            .release_owned_by(&board, "alice-session")
            .await
            .expect("再次释放"),
        0
    );
    let first_task = repositories
        .tasks
        .get(&board, &first)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(first_task.status, TaskStatus::Pending);
    assert!(first_task.owner.is_none());
    assert_eq!(first_task.revision, 3);

    drop(repositories);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重开数据库")
        .repositories();
    let persisted = reopened
        .tasks
        .get(&board, &second)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(persisted.status, TaskStatus::InProgress);
    assert_eq!(persisted.owner.as_ref().map(TaskOwner::label), Some("bob"));
    assert_eq!(persisted.revision, 2);

    let released = reopened
        .tasks
        .release_owned_by(&board, "bob-session")
        .await
        .expect("重开后释放 bob 任务");
    assert_eq!(released, 1);
}
