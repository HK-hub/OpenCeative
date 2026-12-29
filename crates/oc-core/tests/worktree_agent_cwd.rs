//! s18 Worktree 运行时测试：teammate 认领 worktree 任务后在隔离目录执行工具与系统提示词。

mod common;

use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::team_support::{
    NOW_MS, TeamCase, case_with_routes, settings_with, shutdown_and_wait, wait_for_member_status,
};
use common::worktree_support::{seed_bound_worktree, task_snapshot};
use oc_core::harness::TaskStatus;
use oc_core::harness::tasks::{TaskBindOutcome, TaskBindWorktreeRequest, TaskDraft, TaskItem};
use oc_core::harness::team::{TeamMemberStatus, TeamSettings, TeamSpawnRequest};
use oc_protocol::tools;
use serde_json::json;

async fn create_task(case: &TeamCase, subject: &str) -> String {
    case.repositories
        .tasks
        .create(
            &case.lead_session_id,
            TaskDraft {
                subject: subject.to_owned(),
                description: "desc".to_owned(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务")
        .id
}

async fn wait_for_task(
    case: &TeamCase,
    task_id: &str,
    expected: TaskStatus,
    owner: Option<&str>,
) -> TaskItem {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let task = task_snapshot(&case.repositories, &case.lead_session_id, task_id).await;
        let owner_matches = owner.is_none_or(|name| {
            task.owner
                .as_ref()
                .is_some_and(|task_owner| task_owner.label() == name)
        });
        if task.status == expected && owner_matches {
            return task;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待任务状态超时：{task_id} 当前 {:?} owner={:?}",
            task.status,
            task.owner
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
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

async fn spawn_alice(case: &TeamCase, prompt: &str) {
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: prompt.to_owned(),
        })
        .await
        .expect("创建队友");
}

fn prepare_worktree(case: &TeamCase, name: &str) -> std::path::PathBuf {
    let dir = case.root.join(name);
    std::fs::create_dir_all(&dir).expect("创建 worktree 目录");
    std::fs::write(dir.join("marker.txt"), "worktree-marker").expect("写入标记文件");
    dir
}

#[tokio::test]
async fn teammate_worktree_task_runs_tools_in_isolated_cwd() {
    let case = case_with_routes(
        "oc-wt-agent-isolated",
        settings_with(TeamSettings::default()),
        vec![],
    )
    .await;
    let task_id = create_task(&case, "WT-任务").await;
    let worktree_dir = prepare_worktree(&case, "wt-auth");
    let project_dir = case.root.join("project");
    let bound = seed_bound_worktree(
        &case.repositories,
        &case.lead_session_id,
        &task_id,
        "auth-fix",
        &project_dir,
        &worktree_dir,
        NOW_MS,
    )
    .await;
    assert_eq!(bound.revision, 2);

    let read_args = json!({"path": "marker.txt"}).to_string();
    let write_args = json!({"path": "out.txt", "content": "wt-write"}).to_string();
    let update_args = json!({
        "id": task_id,
        "status": "completed",
        "expected_revision": 3
    })
    .to_string();
    case.provider
        .add_route("TASK-WT-STANDBY", final_response("WT-READY"));
    case.provider.add_route(
        "WT-任务",
        tool_response("call-wt-read", tools::READ_FILE, &read_args),
    );
    case.provider.add_route(
        "worktree-marker",
        tool_response("call-wt-write", tools::WRITE_FILE, &write_args),
    );
    case.provider.add_route(
        "已写入",
        tool_response("call-wt-complete", tools::TASK_UPDATE, &update_args),
    );
    case.provider
        .add_route("已更新任务", final_response("WT-DONE"));
    for _ in 0..2 {
        case.provider
            .add_route("from=\"", final_response("LEAD-WT-ACK"));
    }
    spawn_alice(&case, "请待命 TASK-WT-STANDBY").await;

    let finished = wait_for_task(&case, &task_id, TaskStatus::Completed, Some("alice")).await;
    assert_eq!(finished.revision, 4);
    assert_eq!(finished.worktree.as_deref(), Some("auth-fix"));
    assert_eq!(
        std::fs::read_to_string(worktree_dir.join("out.txt")).expect("读取 worktree 输出"),
        "wt-write"
    );
    assert!(
        !case.root.join("project").join("out.txt").exists(),
        "写入不得落在主工作区"
    );
    assert!(
        !case.root.join("project").join("marker.txt").exists(),
        "主工作区不存在 worktree 标记文件"
    );
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn task_claim_tool_triggers_worktree_turn_on_next_loop() {
    let case = case_with_routes(
        "oc-wt-agent-manual",
        settings_with(TeamSettings {
            auto_claim_tasks: false,
            ..TeamSettings::default()
        }),
        vec![],
    )
    .await;
    let task_id = create_task(&case, "WT-手动任务").await;
    let worktree_dir = prepare_worktree(&case, "wt-manual");
    let project_dir = case.root.join("project");
    let bound = seed_bound_worktree(
        &case.repositories,
        &case.lead_session_id,
        &task_id,
        "manual-wt",
        &project_dir,
        &worktree_dir,
        NOW_MS,
    )
    .await;
    assert_eq!(bound.revision, 2);

    let claim_args = json!({"id": task_id, "expected_revision": 2}).to_string();
    let read_args = json!({"path": "marker.txt"}).to_string();
    case.provider.add_route(
        "TASK-MANUAL-WT",
        tool_response("call-manual-claim-wt", tools::TASK_CLAIM, &claim_args),
    );
    case.provider
        .add_route("已认领任务", final_response("CLAIM-ACK"));
    case.provider.add_route(
        "WT-手动任务",
        tool_response("call-manual-wt-read", tools::READ_FILE, &read_args),
    );
    case.provider
        .add_route("worktree-marker", final_response("MANUAL-WT-DONE"));
    for _ in 0..3 {
        case.provider
            .add_route("from=\"", final_response("LEAD-MANUAL-ACK"));
    }
    spawn_alice(&case, "请执行 TASK-MANUAL-WT").await;

    wait_for_lead_message(&case, "MANUAL-WT-DONE").await;
    let claimed = wait_for_task(&case, &task_id, TaskStatus::InProgress, Some("alice")).await;
    assert_eq!(claimed.revision, 3);
    assert_eq!(claimed.worktree.as_deref(), Some("manual-wt"));
    shutdown_and_wait(&case).await;
    let released = task_snapshot(&case.repositories, &case.lead_session_id, &task_id).await;
    assert_eq!(released.status, TaskStatus::Pending);
    assert!(released.owner.is_none());
    assert_eq!(released.revision, 4);
}

#[tokio::test]
async fn missing_worktree_keeps_claim_fail_closed() {
    let case = case_with_routes(
        "oc-wt-agent-missing",
        settings_with(TeamSettings {
            idle_poll_ms: 100,
            ..TeamSettings::default()
        }),
        vec![
            ("TASK-MISSING-WT", final_response("MISSING-READY")),
            ("from=\"", final_response("LEAD-MISSING-ACK")),
        ],
    )
    .await;
    let task_id = create_task(&case, "WT-缺失").await;
    let TaskBindOutcome::Bound(bound) = case
        .repositories
        .tasks
        .bind_worktree(TaskBindWorktreeRequest {
            board_session_id: case.lead_session_id.clone(),
            task_id: task_id.clone(),
            worktree_name: "ghost".to_owned(),
        })
        .await
        .expect("绑定不存在的 worktree")
    else {
        panic!("应绑定成功");
    };
    assert_eq!(bound.revision, 2);

    spawn_alice(&case, "请待命 TASK-MISSING-WT").await;
    let claimed = wait_for_task(&case, &task_id, TaskStatus::InProgress, Some("alice")).await;
    assert_eq!(claimed.revision, 3);
    assert_eq!(claimed.worktree.as_deref(), Some("ghost"));
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    let still_claimed = task_snapshot(&case.repositories, &case.lead_session_id, &task_id).await;
    assert_eq!(still_claimed.status, TaskStatus::InProgress);
    assert_eq!(still_claimed.revision, 3, "不可用时不重试、不回退主目录");

    shutdown_and_wait(&case).await;
    let released = task_snapshot(&case.repositories, &case.lead_session_id, &task_id).await;
    assert_eq!(released.status, TaskStatus::Pending);
    assert!(released.owner.is_none());
    assert_eq!(released.revision, 4);
    assert_eq!(released.worktree.as_deref(), Some("ghost"));
}
