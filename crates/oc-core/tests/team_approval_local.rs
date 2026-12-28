//! s16 关闭审批冒泡时 teammate 审批留在本地会话的集成测试。

mod common;

use common::harness_support::{final_response, tool_response};
use common::team_approval_support::{
    APPROVAL_ALLOW, APPROVAL_ID, approval_event_matches, setup_approval_case, shutdown_team,
    spawn_alice, wait_for_broker_pending, wait_for_event, wait_for_file, wait_for_member_idle,
    wait_for_pending,
};
use oc_core::domain::models::ApprovalResolution;
use oc_protocol::{ApprovalDecision, EventKind, tools};

#[tokio::test]
async fn permission_bubbling_disabled_keeps_approval_in_teammate_session() {
    let case = setup_approval_case(
        "oc-team-approval-local",
        false,
        vec![
            (
                "TASK-APPROVAL-LOCAL",
                tool_response(
                    "call-local",
                    tools::WRITE_FILE,
                    r#"{"path":"local.txt","content":"local"}"#,
                ),
            ),
            ("已写入", final_response("LOCAL-DONE")),
            ("from=\"alice\"", final_response("LEAD-ACK-LOCAL")),
        ],
    )
    .await;
    let member = spawn_alice(&case, "请写入 TASK-APPROVAL-LOCAL").await;
    let pending = wait_for_pending(&case.repositories, &member.session_id).await;
    wait_for_broker_pending(&case.broker, &member.session_id, &pending.id, case.epoch).await;
    assert_eq!(pending.session_id, member.session_id);
    assert!(pending.origin_session_id.is_none());
    assert!(pending.origin_label.is_none());
    assert!(
        case.repositories
            .approvals
            .list_pending(&case.lead_session_id)
            .await
            .expect("查询 lead 审批")
            .is_empty(),
        "关闭冒泡后审批不应进入 lead 会话"
    );
    assert!(
        !case.broker.resolve(
            &case.lead_session_id,
            &pending.id,
            case.epoch,
            ApprovalDecision::Allow
        ),
        "lead 会话不能解析 teammate 本地审批"
    );

    let resolution = case
        .repositories
        .approvals
        .resolve(
            &member.session_id,
            &pending.id,
            APPROVAL_ALLOW,
            case.harness.clock.now_ms(),
        )
        .await
        .expect("写入审批决定");
    assert_eq!(resolution, ApprovalResolution::Resolved);
    assert!(case.broker.resolve(
        &member.session_id,
        &pending.id,
        case.epoch,
        ApprovalDecision::Allow
    ));

    wait_for_file(case.root.join("project").join("local.txt"), "local").await;
    let _ = wait_for_event(
        &case.repositories,
        &member.session_id,
        EventKind::ApprovalRequested,
        approval_event_matches(&pending.id),
    )
    .await;
    wait_for_member_idle(&case, &member.session_id).await;
    let lead_events = case
        .repositories
        .events
        .list_events(&case.lead_session_id, 0, 200)
        .await
        .expect("读取 lead 事件");
    assert!(
        !lead_events.events.iter().any(|event| {
            event.kind == EventKind::ApprovalRequested
                && event
                    .payload
                    .get(APPROVAL_ID)
                    .and_then(serde_json::Value::as_str)
                    == Some(pending.id.as_str())
        }),
        "lead 事件流不应出现 teammate 本地审批"
    );
    shutdown_team(&case).await;
}
