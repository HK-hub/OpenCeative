//! s17 自治任务认领运行时测试：teammate 空闲自动认领、依赖链、并发唯一性与退出释放。

mod common;

use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::team_support::{
    TeamCase, case_with_routes, settings_with, shutdown_and_wait, wait_for_member_status,
};
use oc_core::harness::team::{TeamMemberStatus, TeamSettings, TeamSpawnRequest};
use oc_core::harness::{TaskDraft, TaskItem, TaskStatus};
use oc_protocol::tools;
use serde_json::json;

async fn task_snapshot(case: &TeamCase, task_id: &str) -> TaskItem {
    case.repositories
        .tasks
        .get(&case.lead_session_id, task_id)
        .await
        .expect("读取任务")
        .expect("任务存在")
}

async fn wait_for_task_status(case: &TeamCase, task_id: &str, expected: TaskStatus) -> TaskItem {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let task = task_snapshot(case, task_id).await;
        if task.status == expected {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待任务状态超时：{} 当前 {:?}",
            task_id,
            task.status
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn wait_for_task_owner(case: &TeamCase, task_id: &str, owner_name: &str) -> TaskItem {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let task = task_snapshot(case, task_id).await;
        if task
            .owner
            .as_ref()
            .is_some_and(|owner| owner.label() == owner_name)
        {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待任务 owner={owner_name} 超时：{task_id} 当前 {:?}",
            task.owner
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn create_task(case: &TeamCase, subject: &str, blocked_by: Vec<String>) -> String {
    case.repositories
        .tasks
        .create(
            &case.lead_session_id,
            TaskDraft {
                subject: subject.to_owned(),
                description: format!("完成 {subject}"),
                blocked_by,
            },
        )
        .await
        .expect("创建任务")
        .id
}

async fn wait_for_lead_message(case: &TeamCase, needle: &str) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let messages = case
            .repositories
            .team
            .list_messages(&case.lead_session_id, 20)
            .await
            .expect("读取 lead 邮箱");
        if messages
            .iter()
            .any(|message| message.content.contains(needle))
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待 lead 消息超时：{needle}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

async fn spawn_teammate(case: &TeamCase, name: &str, prompt: &str) {
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: name.to_owned(),
            role: "backend".to_owned(),
            prompt: prompt.to_owned(),
        })
        .await
        .expect("创建队友");
}

fn complete_args(task_id: &str) -> String {
    json!({"id": task_id, "status": "completed", "expected_revision": 2}).to_string()
}

#[tokio::test]
async fn teammate_auto_claims_blocked_chain_and_completes() {
    let case = case_with_routes(
        "oc-team-autonomous-chain",
        settings_with(TeamSettings {
            idle_poll_ms: 100,
            ..TeamSettings::default()
        }),
        vec![("TASK-STANDBY-CHAIN", final_response("ALICE-READY"))],
    )
    .await;
    let first = create_task(&case, "自动认领链-1", Vec::new()).await;
    let second = create_task(&case, "自动认领链-2", vec![first.clone()]).await;
    case.provider.add_route(
        "自动认领链-1",
        tool_response("call-chain-1", tools::TASK_UPDATE, &complete_args(&first)),
    );
    case.provider
        .add_route("已更新任务", final_response("DONE-CHAIN-1"));
    case.provider.add_route(
        "自动认领链-2",
        tool_response("call-chain-2", tools::TASK_UPDATE, &complete_args(&second)),
    );
    case.provider
        .add_route("已更新任务", final_response("DONE-CHAIN-2"));
    for _ in 0..3 {
        case.provider
            .add_route("from=\"", final_response("LEAD-ACK"));
    }
    spawn_teammate(&case, "alice", "请待命 TASK-STANDBY-CHAIN").await;

    let first_done = wait_for_task_status(&case, &first, TaskStatus::Completed).await;
    assert_eq!(first_done.revision, 3);
    assert_eq!(first_done.owner.as_ref().map(|o| o.label()), Some("alice"));
    let second_done = wait_for_task_status(&case, &second, TaskStatus::Completed).await;
    assert_eq!(second_done.revision, 3);
    assert_eq!(second_done.owner.as_ref().map(|o| o.label()), Some("alice"));

    wait_for_lead_message(&case, "DONE-CHAIN-1").await;
    wait_for_lead_message(&case, "DONE-CHAIN-2").await;
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn idle_poll_discovers_late_task_and_shutdown_releases_claim() {
    let case = case_with_routes(
        "oc-team-autonomous-late",
        settings_with(TeamSettings {
            idle_poll_ms: 100,
            ..TeamSettings::default()
        }),
        vec![
            ("TASK-STANDBY-LATE", final_response("LATE-READY")),
            ("后置认领任务", final_response("LATE-DONE")),
            ("from=\"", final_response("LEAD-ACK-1")),
            ("from=\"", final_response("LEAD-ACK-2")),
        ],
    )
    .await;
    spawn_teammate(&case, "alice", "请待命 TASK-STANDBY-LATE").await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let late = create_task(&case, "后置认领任务", Vec::new()).await;
    let claimed = wait_for_task_owner(&case, &late, "alice").await;
    assert_eq!(claimed.status, TaskStatus::InProgress);
    assert_eq!(claimed.revision, 2);

    shutdown_and_wait(&case).await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let released = task_snapshot(&case, &late).await;
        if released.status == TaskStatus::Pending && released.owner.is_none() {
            assert_eq!(released.revision, 3, "释放后 revision 应递增");
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "等待任务释放超时");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

#[tokio::test]
async fn auto_claim_disabled_leaves_task_unclaimed() {
    let case = case_with_routes(
        "oc-team-autonomous-off",
        settings_with(TeamSettings {
            auto_claim_tasks: false,
            ..TeamSettings::default()
        }),
        vec![
            ("TASK-STANDBY-OFF", final_response("OFF-READY")),
            ("from=\"", final_response("LEAD-ACK")),
        ],
    )
    .await;
    let task_id = create_task(&case, "禁用自动认领", Vec::new()).await;
    spawn_teammate(&case, "alice", "请待命 TASK-STANDBY-OFF").await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let task = task_snapshot(&case, &task_id).await;
    assert_eq!(task.status, TaskStatus::Pending);
    assert!(task.owner.is_none());
    assert_eq!(task.revision, 1);
    shutdown_and_wait(&case).await;
    let after = task_snapshot(&case, &task_id).await;
    assert_eq!(after.status, TaskStatus::Pending);
    assert!(after.owner.is_none());
    assert_eq!(after.revision, 1);
}

#[tokio::test]
async fn concurrent_teammates_each_claim_one_task() {
    let case = case_with_routes(
        "oc-team-autonomous-concurrent",
        settings_with(TeamSettings {
            idle_poll_ms: 100,
            ..TeamSettings::default()
        }),
        vec![],
    )
    .await;
    let first = create_task(&case, "并发任务-A", Vec::new()).await;
    let second = create_task(&case, "并发任务-B", Vec::new()).await;
    case.provider
        .add_route("TASK-STANDBY-ALICE", final_response("ALICE-READY"));
    case.provider
        .add_route("TASK-STANDBY-BOB", final_response("BOB-READY"));
    case.provider.add_route(
        "并发任务-A",
        tool_response("call-conc-a", tools::TASK_UPDATE, &complete_args(&first)),
    );
    case.provider.add_route(
        "并发任务-B",
        tool_response("call-conc-b", tools::TASK_UPDATE, &complete_args(&second)),
    );
    case.provider
        .add_route("已更新任务", final_response("DONE-CONCURRENT-1"));
    case.provider
        .add_route("已更新任务", final_response("DONE-CONCURRENT-2"));
    for _ in 0..4 {
        case.provider
            .add_route("from=\"", final_response("LEAD-ACK"));
    }
    spawn_teammate(&case, "alice", "请待命 TASK-STANDBY-ALICE").await;
    spawn_teammate(&case, "bob", "请待命 TASK-STANDBY-BOB").await;

    let first_done = wait_for_task_status(&case, &first, TaskStatus::Completed).await;
    let second_done = wait_for_task_status(&case, &second, TaskStatus::Completed).await;
    assert_eq!(first_done.revision, 3);
    assert_eq!(second_done.revision, 3);
    let mut owners = [
        first_done.owner.as_ref().map(|o| o.label().to_owned()),
        second_done.owner.as_ref().map(|o| o.label().to_owned()),
    ];
    owners.sort();
    assert_eq!(
        owners,
        [Some("alice".to_owned()), Some("bob".to_owned())],
        "每个任务应由不同队友认领完成"
    );
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn teammate_task_claim_tool_uses_board_actor() {
    let case = case_with_routes(
        "oc-team-autonomous-manual",
        settings_with(TeamSettings {
            auto_claim_tasks: false,
            ..TeamSettings::default()
        }),
        vec![],
    )
    .await;
    let task_id = create_task(&case, "手动认领任务", Vec::new()).await;
    let claim_args = json!({"id": task_id, "expected_revision": 1}).to_string();
    case.provider.add_route(
        "TASK-CLAIM-MANUAL",
        tool_response("call-manual-claim", tools::TASK_CLAIM, &claim_args),
    );
    case.provider
        .add_route("已认领任务", final_response("MANUAL-DONE"));
    case.provider
        .add_route("from=\"", final_response("LEAD-ACK"));
    spawn_teammate(&case, "alice", "请执行 TASK-CLAIM-MANUAL").await;

    let claimed = wait_for_task_owner(&case, &task_id, "alice").await;
    assert_eq!(claimed.status, TaskStatus::InProgress);
    assert_eq!(claimed.revision, 2);
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    shutdown_and_wait(&case).await;
    let released = task_snapshot(&case, &task_id).await;
    assert_eq!(released.status, TaskStatus::Pending);
    assert!(released.owner.is_none());
    assert_eq!(released.revision, 3);
}
