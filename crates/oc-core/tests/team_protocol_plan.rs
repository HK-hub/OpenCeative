//! s16 团队协议计划审批场景：阻塞提交、批准/拒绝反馈、超时 fail closed 与角色校验。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::{tool_context, wait_until};
use common::team_support::{
    case_with_routes, member_session, settings_with, shutdown_and_wait, wait_for_member_status,
    wait_for_request,
};
use oc_core::harness::team::{
    TeamMemberStatus, TeamPlanResolveRequest, TeamPlanSubmitRequest, TeamRequestKind,
    TeamRequestStatus, TeamSettings, TeamShutdownRequest, TeamSpawnRequest,
};
use oc_protocol::tools;
use serde_json::json;
use tokio::sync::watch;

#[tokio::test]
async fn plan_submission_blocks_until_lead_approves() {
    let case = case_with_routes(
        "oc-team-plan-approve",
        settings_with(TeamSettings::default()),
        vec![
            (
                "TASK-PLAN-APPROVE",
                tool_response(
                    "call-plan-approve",
                    tools::SUBMIT_PLAN,
                    r#"{"plan":"1. 读取模块\n2. 修改实现","summary":"重构方案"}"#,
                ),
            ),
            ("plan_approval_request", final_response("LEAD-SAW-PLAN")),
            ("计划请求", final_response("PLAN-APPROVED-DONE")),
            ("from=\"alice\"", final_response("LEAD-ACK-PLAN")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-PLAN-APPROVE".to_owned(),
        })
        .await
        .expect("创建队友");
    let row = wait_for_request(
        &case,
        TeamRequestKind::PlanApproval,
        TeamRequestStatus::Pending,
    )
    .await;
    assert!(row.payload.contains("读取模块"));
    wait_until(5_000, || {
        let repositories = case.repositories.clone();
        let lead = case.lead_session_id.clone();
        async move {
            repositories
                .team
                .list_messages(&lead, 10)
                .await
                .map(|messages| {
                    messages.iter().any(|message| {
                        message.kind == oc_core::harness::TeamMessageKind::PlanApprovalRequest
                            && message.priority == oc_core::harness::TeamMessagePriority::Control
                            && message.content.contains("request_id")
                    })
                })
                .unwrap_or(false)
        }
    })
    .await;

    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::clone(&case.settings),
    );
    let tool = case
        .tools
        .get(tools::PLAN_APPROVAL_RESPONSE)
        .expect("注册 plan_approval_response");
    let output = tool
        .execute(
            &context,
            json!({"request_id": row.id, "approve": true, "feedback": "可以执行"}),
        )
        .await
        .expect("批准计划");
    assert!(!output.is_error, "{}", output.content);
    assert!(output.content.contains("已批准计划请求"));
    wait_until(5_000, || {
        let repositories = case.repositories.clone();
        let lead = case.lead_session_id.clone();
        async move {
            repositories
                .team
                .list_messages(&lead, 20)
                .await
                .map(|messages| {
                    messages
                        .iter()
                        .any(|message| message.content.contains("PLAN-APPROVED-DONE"))
                })
                .unwrap_or(false)
        }
    })
    .await;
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
    assert_eq!(stored.status, TeamRequestStatus::Approved);
    assert_eq!(stored.resolution.as_deref(), Some("可以执行"));
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn plan_rejection_returns_feedback_to_teammate() {
    let case = case_with_routes(
        "oc-team-plan-reject",
        settings_with(TeamSettings::default()),
        vec![
            (
                "TASK-PLAN-REJECT",
                tool_response(
                    "call-plan-reject",
                    tools::SUBMIT_PLAN,
                    r#"{"plan":"1. 直接改代码"}"#,
                ),
            ),
            ("plan_approval_request", final_response("LEAD-SAW-REJECT")),
            ("计划请求", final_response("PLAN-REVISED")),
            ("from=\"alice\"", final_response("LEAD-ACK-REVISED")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-PLAN-REJECT".to_owned(),
        })
        .await
        .expect("创建队友");
    let row = wait_for_request(
        &case,
        TeamRequestKind::PlanApproval,
        TeamRequestStatus::Pending,
    )
    .await;
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::clone(&case.settings),
    );
    let tool = case
        .tools
        .get(tools::PLAN_APPROVAL_RESPONSE)
        .expect("注册 plan_approval_response");
    let output = tool
        .execute(
            &context,
            json!({"request_id": row.id, "approve": false, "feedback": "补充测试与回滚步骤"}),
        )
        .await
        .expect("拒绝计划");
    assert!(output.content.contains("已拒绝计划请求"));
    wait_until(5_000, || {
        let repositories = case.repositories.clone();
        let lead = case.lead_session_id.clone();
        async move {
            repositories
                .team
                .list_messages(&lead, 20)
                .await
                .map(|messages| {
                    messages
                        .iter()
                        .any(|message| message.content.contains("PLAN-REVISED"))
                })
                .unwrap_or(false)
        }
    })
    .await;
    let stored = case
        .repositories
        .team_requests
        .get_request(&row.id)
        .await
        .expect("读取请求")
        .expect("请求存在");
    assert_eq!(stored.status, TeamRequestStatus::Rejected);
    assert_eq!(stored.resolution.as_deref(), Some("补充测试与回滚步骤"));
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn plan_timeout_fails_closed_and_rejects_bad_roles() {
    let settings = TeamSettings {
        plan_approval_timeout_ms: 100,
        ..TeamSettings::default()
    };
    let case = case_with_routes(
        "oc-team-plan-timeout",
        settings_with(settings),
        vec![
            (
                "TASK-PLAN-TIMEOUT",
                tool_response(
                    "call-plan-timeout",
                    tools::SUBMIT_PLAN,
                    r#"{"plan":"1. 需要审批"}"#,
                ),
            ),
            ("plan_approval_request", final_response("LEAD-SAW-TIMEOUT")),
            ("团队协议请求已过期", final_response("PLAN-TIMEOUT-DONE")),
            ("from=\"alice\"", final_response("LEAD-TIMEOUT-ACK")),
        ],
    )
    .await;
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-PLAN-TIMEOUT".to_owned(),
        })
        .await
        .expect("创建队友");
    let row = wait_for_request(
        &case,
        TeamRequestKind::PlanApproval,
        TeamRequestStatus::Pending,
    )
    .await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let stored = case
            .repositories
            .team_requests
            .get_request(&row.id)
            .await
            .expect("读取请求")
            .expect("请求存在");
        if stored.status == TeamRequestStatus::Expired {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "计划审批未超时");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let alice_session = member_session(&case, "alice").await;
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let error = case
        .manager
        .submit_plan(
            TeamPlanSubmitRequest {
                session_id: case.lead_session_id.clone(),
                summary: None,
                plan: "lead 不能提交".to_owned(),
            },
            cancel_rx.clone(),
        )
        .await
        .expect_err("lead 不能提交计划");
    assert!(error.to_string().contains("只有团队成员"));
    let error = case
        .manager
        .resolve_plan(TeamPlanResolveRequest {
            lead_session_id: alice_session.clone(),
            request_id: row.id.clone(),
            approve: true,
            feedback: None,
        })
        .await
        .expect_err("teammate 不能审批计划");
    assert!(error.to_string().contains("只有团队 lead"));
    let error = case
        .manager
        .request_shutdown(
            TeamShutdownRequest {
                lead_session_id: alice_session.clone(),
                target_name: "alice".to_owned(),
                reason: None,
            },
            cancel_rx.clone(),
        )
        .await
        .expect_err("teammate 不能发起关闭");
    assert!(error.to_string().contains("只有团队 lead"));
    let error = case
        .manager
        .resolve_plan(TeamPlanResolveRequest {
            lead_session_id: case.lead_session_id.clone(),
            request_id: "missing-request".to_owned(),
            approve: true,
            feedback: None,
        })
        .await
        .expect_err("未知请求必须拒绝");
    assert!(error.to_string().contains("不存在"));
    drop(cancel_tx);
    shutdown_and_wait(&case).await;
}
