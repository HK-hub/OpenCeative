//! s16 teammate 审批冒泡集成测试：审批归属 lead 会话、controller epoch 校验与拒绝不产生副作用。

mod common;

use common::harness_support::{final_response, tool_response};
use common::team_approval_support::{
    APPROVAL_ALLOW, APPROVAL_DENY, DECISION, ORIGIN_LABEL, ORIGIN_SESSION_ID, STATUS,
    STATUS_REJECTED, approval_event_matches, setup_approval_case, shutdown_team, spawn_alice,
    wait_for_broker_pending, wait_for_event, wait_for_file, wait_for_member_idle, wait_for_pending,
};
use oc_core::domain::models::ApprovalResolution;
use oc_protocol::{ApprovalDecision, EventKind, tools};

#[tokio::test]
async fn teammate_approval_bubbles_to_lead_and_requires_lead_epoch() {
    let case = setup_approval_case(
        "oc-team-approval-allow",
        true,
        vec![
            (
                "TASK-APPROVAL-ALLOW",
                tool_response(
                    "call-allow",
                    tools::WRITE_FILE,
                    r#"{"path":"approved.txt","content":"approved"}"#,
                ),
            ),
            ("已写入", final_response("APPROVAL-DONE")),
            ("from=\"alice\"", final_response("LEAD-ACK")),
        ],
    )
    .await;
    let member = spawn_alice(&case, "请写入 TASK-APPROVAL-ALLOW").await;
    let pending = wait_for_pending(&case.repositories, &case.lead_session_id).await;
    assert_eq!(pending.session_id, case.lead_session_id);
    assert_eq!(
        pending.origin_session_id.as_deref(),
        Some(member.session_id.as_str())
    );
    assert_eq!(pending.origin_label.as_deref(), Some("alice"));
    assert!(
        pending.summary.contains("队友 alice"),
        "{}",
        pending.summary
    );
    assert!(
        case.repositories
            .approvals
            .list_pending(&member.session_id)
            .await
            .expect("查询 teammate 审批")
            .is_empty(),
        "冒泡后审批不应留在 teammate 会话"
    );

    let requested = wait_for_event(
        &case.repositories,
        &case.lead_session_id,
        EventKind::ApprovalRequested,
        approval_event_matches(&pending.id),
    )
    .await;
    assert_eq!(
        requested.payload.get(ORIGIN_SESSION_ID),
        Some(&serde_json::json!(member.session_id))
    );
    assert_eq!(
        requested.payload.get(ORIGIN_LABEL),
        Some(&serde_json::json!("alice"))
    );

    wait_for_broker_pending(&case.broker, &case.lead_session_id, &pending.id, case.epoch).await;
    assert!(
        !case.broker.resolve(
            &member.session_id,
            &pending.id,
            case.epoch,
            ApprovalDecision::Allow
        ),
        "teammate 会话不能解析冒泡审批"
    );
    assert!(
        !case.broker.resolve(
            &case.lead_session_id,
            &pending.id,
            case.epoch + 1,
            ApprovalDecision::Allow
        ),
        "错误 controller epoch 不能解析审批"
    );
    assert!(
        case.broker
            .can_resolve(&case.lead_session_id, &pending.id, case.epoch)
    );

    let resolution = case
        .repositories
        .approvals
        .resolve(
            &case.lead_session_id,
            &pending.id,
            APPROVAL_ALLOW,
            case.harness.clock.now_ms(),
        )
        .await
        .expect("写入审批决定");
    assert_eq!(resolution, ApprovalResolution::Resolved);
    assert!(case.broker.resolve(
        &case.lead_session_id,
        &pending.id,
        case.epoch,
        ApprovalDecision::Allow
    ));

    wait_for_file(case.root.join("project").join("approved.txt"), "approved").await;
    let resolved = wait_for_event(
        &case.repositories,
        &case.lead_session_id,
        EventKind::ApprovalResolved,
        approval_event_matches(&pending.id),
    )
    .await;
    assert_eq!(
        resolved.payload.get(DECISION),
        Some(&serde_json::json!(APPROVAL_ALLOW))
    );
    wait_for_member_idle(&case, &member.session_id).await;
    shutdown_team(&case).await;
}

#[tokio::test]
async fn teammate_approval_denied_in_lead_skips_side_effect() {
    let case = setup_approval_case(
        "oc-team-approval-deny",
        true,
        vec![
            (
                "TASK-APPROVAL-DENY",
                tool_response(
                    "call-deny",
                    tools::WRITE_FILE,
                    r#"{"path":"denied.txt","content":"should-not-exist"}"#,
                ),
            ),
            ("用户拒绝了该工具调用", final_response("DENY-ACK")),
            ("from=\"alice\"", final_response("LEAD-ACK-DENY")),
        ],
    )
    .await;
    let member = spawn_alice(&case, "请写入 TASK-APPROVAL-DENY").await;
    let pending = wait_for_pending(&case.repositories, &case.lead_session_id).await;
    wait_for_broker_pending(&case.broker, &case.lead_session_id, &pending.id, case.epoch).await;

    let resolution = case
        .repositories
        .approvals
        .resolve(
            &case.lead_session_id,
            &pending.id,
            APPROVAL_DENY,
            case.harness.clock.now_ms(),
        )
        .await
        .expect("写入拒绝决定");
    assert_eq!(resolution, ApprovalResolution::Resolved);
    assert!(case.broker.resolve(
        &case.lead_session_id,
        &pending.id,
        case.epoch,
        ApprovalDecision::Deny
    ));

    let rejected = wait_for_event(
        &case.repositories,
        &member.session_id,
        EventKind::ToolCallCompleted,
        |event| {
            event
                .payload
                .get(STATUS)
                .and_then(serde_json::Value::as_str)
                == Some(STATUS_REJECTED)
        },
    )
    .await;
    assert_eq!(
        rejected.payload.get(STATUS),
        Some(&serde_json::json!(STATUS_REJECTED))
    );
    wait_for_member_idle(&case, &member.session_id).await;
    assert!(
        !case.root.join("project").join("denied.txt").exists(),
        "被拒绝的工具调用不得产生文件"
    );
    let resolved = wait_for_event(
        &case.repositories,
        &case.lead_session_id,
        EventKind::ApprovalResolved,
        approval_event_matches(&pending.id),
    )
    .await;
    assert_eq!(
        resolved.payload.get(DECISION),
        Some(&serde_json::json!(APPROVAL_DENY))
    );
    shutdown_team(&case).await;
}
