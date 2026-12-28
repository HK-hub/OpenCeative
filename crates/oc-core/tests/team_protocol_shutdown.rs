//! s16 团队协议 shutdown 场景：批准优雅停止、拒绝继续工作与宽限超时强制停止。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::team_support::{
    NOW_MS, case_with_routes, settings_with, shutdown_and_wait, wait_for_member_status,
    wait_for_request,
};
use oc_core::harness::team::{
    TeamMemberStatus, TeamRequestDraft, TeamRequestInsert, TeamRequestKind, TeamRequestStatus,
    TeamSettings, TeamShutdownOutcome, TeamShutdownRequest, TeamShutdownResponseRequest,
    TeamSpawnRequest,
};
use oc_protocol::tools;
use serde_json::json;
use tokio::sync::{Notify, watch};

#[tokio::test]
async fn shutdown_approved_stops_teammate_gracefully() {
    let case = case_with_routes(
        "oc-team-shutdown-ok",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-SHUTDOWN-OK", final_response("READY-OK")),
            ("from=\"alice\"", final_response("LEAD-READY-ACK")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-SHUTDOWN-OK".to_owned(),
        })
        .await
        .expect("创建队友");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let release = Arc::new(Notify::new());
    case.provider
        .block_on("shutdown_request", Arc::clone(&release));
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let manager = Arc::clone(&case.manager);
    let lead = case.lead_session_id.clone();
    let task = tokio::spawn(async move {
        manager
            .request_shutdown(
                TeamShutdownRequest {
                    lead_session_id: lead,
                    target_name: "alice".to_owned(),
                    reason: Some("任务完成".to_owned()),
                },
                cancel_rx,
            )
            .await
    });
    let row = wait_for_request(&case, TeamRequestKind::Shutdown, TeamRequestStatus::Pending).await;
    let args = json!({"request_id": row.id, "approve": true}).to_string();
    case.provider.add_route(
        "shutdown_request",
        tool_response("call-shutdown-ok", tools::SHUTDOWN_RESPONSE, &args),
    );
    case.provider
        .add_route("将在本轮结束后退出", final_response("BYE"));
    release.notify_one();

    let outcome = task
        .await
        .expect("shutdown 任务不 panic")
        .expect("shutdown 成功");
    assert_eq!(outcome, TeamShutdownOutcome::Approved);
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Stopped,
    )
    .await;
    let stored = case
        .repositories
        .team_requests
        .get_request(&row.id)
        .await
        .expect("读取请求")
        .expect("请求存在");
    assert_eq!(stored.status, TeamRequestStatus::Approved);
    drop(cancel_tx);
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn stale_shutdown_request_without_waiter_fails_closed() {
    let case = case_with_routes(
        "oc-team-shutdown-stale",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-SHUTDOWN-STALE", final_response("READY-STALE")),
            ("from=\"alice\"", final_response("LEAD-STALE-ACK")),
        ],
    )
    .await;
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-SHUTDOWN-STALE".to_owned(),
        })
        .await
        .expect("创建队友");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    let TeamRequestInsert::Created(row) = case
        .repositories
        .team_requests
        .create_request(TeamRequestDraft {
            team_id: case.lead_session_id.clone(),
            kind: TeamRequestKind::Shutdown,
            requester_session_id: case.lead_session_id.clone(),
            requester_name: "lead".to_owned(),
            target_session_id: member.session_id.clone(),
            target_name: "alice".to_owned(),
            payload: "残留请求".to_owned(),
            created_at_ms: NOW_MS,
            expires_at_ms: Some(NOW_MS + 30_000),
        })
        .await
        .expect("创建无等待者请求")
    else {
        panic!("应创建成功");
    };
    let error = case
        .manager
        .respond_shutdown(TeamShutdownResponseRequest {
            session_id: member.session_id.clone(),
            request_id: row.id.clone(),
            approve: true,
            reason: None,
        })
        .await
        .expect_err("无活跃等待者必须拒绝");
    assert!(error.to_string().contains("已失效或不再等待"), "{error}");
    let stored = case
        .repositories
        .team_requests
        .get_request(&row.id)
        .await
        .expect("读取请求")
        .expect("请求存在");
    assert_eq!(stored.status, TeamRequestStatus::Cancelled);
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn shutdown_rejected_keeps_teammate_working() {
    let case = case_with_routes(
        "oc-team-shutdown-reject",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-SHUTDOWN-REJECT", final_response("READY-REJECT")),
            ("from=\"alice\"", final_response("LEAD-ACK-1")),
            ("已拒绝关闭请求并继续工作", final_response("STILL-WORKING")),
            ("from=\"alice\"", final_response("LEAD-ACK-2")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-SHUTDOWN-REJECT".to_owned(),
        })
        .await
        .expect("创建队友");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let release = Arc::new(Notify::new());
    case.provider
        .block_on("shutdown_request", Arc::clone(&release));
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let manager = Arc::clone(&case.manager);
    let lead = case.lead_session_id.clone();
    let task = tokio::spawn(async move {
        manager
            .request_shutdown(
                TeamShutdownRequest {
                    lead_session_id: lead,
                    target_name: "alice".to_owned(),
                    reason: None,
                },
                cancel_rx,
            )
            .await
    });
    let row = wait_for_request(&case, TeamRequestKind::Shutdown, TeamRequestStatus::Pending).await;
    let args = json!({
        "request_id": row.id,
        "approve": false,
        "reason": "还有未完成任务"
    })
    .to_string();
    case.provider.add_route(
        "shutdown_request",
        tool_response("call-shutdown-reject", tools::SHUTDOWN_RESPONSE, &args),
    );
    release.notify_one();

    let outcome = task
        .await
        .expect("shutdown 任务不 panic")
        .expect("shutdown 成功");
    assert_eq!(
        outcome,
        TeamShutdownOutcome::Rejected {
            reason: "还有未完成任务".to_owned()
        }
    );
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    let stored = case
        .repositories
        .team_requests
        .get_request(&row.id)
        .await
        .expect("读取请求")
        .expect("请求存在");
    assert_eq!(stored.status, TeamRequestStatus::Rejected);
    assert_eq!(stored.resolution.as_deref(), Some("还有未完成任务"));
    drop(cancel_tx);
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn shutdown_timeout_force_stops_unresponsive_teammate() {
    let settings = TeamSettings {
        shutdown_grace_ms: 100,
        ..TeamSettings::default()
    };
    let case = case_with_routes(
        "oc-team-shutdown-timeout",
        settings_with(settings),
        vec![
            ("TASK-SHUTDOWN-TIMEOUT", final_response("READY-TIMEOUT")),
            ("from=\"alice\"", final_response("LEAD-TIMEOUT-ACK")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-SHUTDOWN-TIMEOUT".to_owned(),
        })
        .await
        .expect("创建队友");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let never_release = Arc::new(Notify::new());
    case.provider
        .block_on("shutdown_request", Arc::clone(&never_release));
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let outcome = case
        .manager
        .request_shutdown(
            TeamShutdownRequest {
                lead_session_id: case.lead_session_id.clone(),
                target_name: "alice".to_owned(),
                reason: None,
            },
            cancel_rx,
        )
        .await
        .expect("超时返回结果");
    assert_eq!(outcome, TeamShutdownOutcome::Expired);
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Cancelled,
    )
    .await;
    let rows = case
        .repositories
        .team_requests
        .list_requests(&case.lead_session_id, 10)
        .await
        .expect("读取请求");
    assert!(
        rows.iter()
            .any(|row| row.status == TeamRequestStatus::Expired)
    );
    drop(cancel_tx);
    shutdown_and_wait(&case).await;
}
