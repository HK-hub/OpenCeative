//! s16 团队协议持久化契约测试：消息优先级分层、协议请求唯一性与原子状态迁移。

mod common;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::SqliteDatabase;
use oc_core::domain::error::StoreError;
use oc_core::harness::team::{
    TeamDraft, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus, TeamMessageDraft,
    TeamMessageKind, TeamMessagePriority, TeamRequestDraft, TeamRequestInsert, TeamRequestKind,
    TeamRequestResolution, TeamRequestStatus,
};

const T0: u64 = 10_000;

async fn team_with_member(prefix: &str) -> (std::path::PathBuf, Repositories, String, String) {
    let root = temp_root(prefix);
    let (repositories, lead_session_id) = setup_session(&root).await;
    let project_id = repositories
        .sessions
        .get_session(&lead_session_id)
        .await
        .expect("读取 lead 会话")
        .expect("lead 存在")
        .project_id;
    repositories
        .team
        .ensure_team(TeamDraft {
            lead_session_id: lead_session_id.clone(),
            project_id,
            name: "protocol team".to_owned(),
            created_at_ms: T0,
        })
        .await
        .expect("创建团队");
    let alice_session = repositories
        .sessions
        .create_subagent_session(&lead_session_id, "teammate: alice".to_owned())
        .await
        .expect("创建 teammate 会话")
        .id;
    let inserted = repositories
        .team
        .create_member(
            TeamMemberDraft {
                session_id: alice_session.clone(),
                team_id: lead_session_id.clone(),
                name: "alice".to_owned(),
                role: "backend".to_owned(),
                status: TeamMemberStatus::Running,
                created_at_ms: T0,
            },
            4,
        )
        .await
        .expect("注册成员");
    assert!(matches!(inserted, TeamMemberInsert::Created(_)));
    (root, repositories, lead_session_id, alice_session)
}

fn message_draft(
    team_id: &str,
    sender: (&str, &str),
    recipient: (&str, &str),
    kind: TeamMessageKind,
    content: &str,
    created_at_ms: u64,
) -> TeamMessageDraft {
    TeamMessageDraft {
        team_id: team_id.to_owned(),
        sender_session_id: sender.0.to_owned(),
        sender_name: sender.1.to_owned(),
        recipient_session_id: recipient.0.to_owned(),
        recipient_name: recipient.1.to_owned(),
        kind,
        priority: TeamMessagePriority::for_message(kind, sender.0 == team_id),
        content: content.to_owned(),
        created_at_ms,
    }
}

#[tokio::test]
async fn mailbox_claims_highest_priority_tier_before_lead_and_peer() {
    let (_root, repositories, lead, alice) = team_with_member("oc-team-priority").await;
    let bob_session = repositories
        .sessions
        .create_subagent_session(&lead, "teammate: bob".to_owned())
        .await
        .expect("创建 bob 会话")
        .id;
    repositories
        .team
        .create_member(
            TeamMemberDraft {
                session_id: bob_session.clone(),
                team_id: lead.clone(),
                name: "bob".to_owned(),
                role: "reviewer".to_owned(),
                status: TeamMemberStatus::Running,
                created_at_ms: T0,
            },
            4,
        )
        .await
        .expect("注册 bob");
    repositories
        .team
        .enqueue_messages(vec![
            message_draft(
                &lead,
                (&bob_session, "bob"),
                (&alice, "alice"),
                TeamMessageKind::Message,
                "peer-first",
                T0,
            ),
            message_draft(
                &lead,
                (&lead, "lead"),
                (&alice, "alice"),
                TeamMessageKind::Message,
                "lead-second",
                T0 + 1,
            ),
            message_draft(
                &lead,
                (&lead, "lead"),
                (&alice, "alice"),
                TeamMessageKind::ShutdownRequest,
                "control-third",
                T0 + 2,
            ),
        ])
        .await
        .expect("入队三类消息");

    let control = repositories
        .team
        .claim_pending_messages(&alice, 10, T0 + 10)
        .await
        .expect("领取控制层");
    assert_eq!(control.len(), 1);
    assert_eq!(control[0].content, "control-third");
    assert_eq!(control[0].priority, TeamMessagePriority::Control);

    let lead_tier = repositories
        .team
        .claim_pending_messages(&alice, 10, T0 + 20)
        .await
        .expect("领取 lead 层");
    assert_eq!(lead_tier.len(), 1);
    assert_eq!(lead_tier[0].content, "lead-second");
    assert_eq!(lead_tier[0].priority, TeamMessagePriority::Lead);

    let peer_tier = repositories
        .team
        .claim_pending_messages(&alice, 10, T0 + 30)
        .await
        .expect("领取 peer 层");
    assert_eq!(peer_tier.len(), 1);
    assert_eq!(peer_tier[0].content, "peer-first");
    assert_eq!(peer_tier[0].priority, TeamMessagePriority::Peer);
    assert!(
        repositories
            .team
            .claim_pending_messages(&alice, 10, T0 + 40)
            .await
            .expect("重新领取")
            .is_empty()
    );
}

#[tokio::test]
async fn team_requests_enforce_uniqueness_and_atomic_resolution() {
    let (root, repositories, lead, alice) = team_with_member("oc-team-requests").await;
    let shutdown_draft = || TeamRequestDraft {
        team_id: lead.clone(),
        kind: TeamRequestKind::Shutdown,
        requester_session_id: lead.clone(),
        requester_name: "lead".to_owned(),
        target_session_id: alice.clone(),
        target_name: "alice".to_owned(),
        payload: "wrap up".to_owned(),
        created_at_ms: T0,
        expires_at_ms: Some(T0 + 30_000),
    };
    let created = repositories
        .team_requests
        .create_request(shutdown_draft())
        .await
        .expect("创建 shutdown 请求");
    let TeamRequestInsert::Created(shutdown) = created else {
        panic!("应创建成功：{created:?}");
    };
    assert_eq!(shutdown.status, TeamRequestStatus::Pending);
    assert_eq!(
        repositories
            .team_requests
            .create_request(shutdown_draft())
            .await
            .expect("重复创建"),
        TeamRequestInsert::DuplicatePending
    );

    let plan_draft = || TeamRequestDraft {
        team_id: lead.clone(),
        kind: TeamRequestKind::PlanApproval,
        requester_session_id: alice.clone(),
        requester_name: "alice".to_owned(),
        target_session_id: lead.clone(),
        target_name: "lead".to_owned(),
        payload: "1. 修改模块".to_owned(),
        created_at_ms: T0,
        expires_at_ms: Some(T0 + 60_000),
    };
    let TeamRequestInsert::Created(plan) = repositories
        .team_requests
        .create_request(plan_draft())
        .await
        .expect("创建计划请求")
    else {
        panic!("计划请求应创建成功");
    };
    assert_eq!(
        repositories
            .team_requests
            .create_request(plan_draft())
            .await
            .expect("重复计划请求"),
        TeamRequestInsert::DuplicatePending
    );

    let approved = repositories
        .team_requests
        .resolve_request(&shutdown.id, TeamRequestStatus::Approved, None, T0 + 10)
        .await
        .expect("批准 shutdown");
    let TeamRequestResolution::Resolved(approved) = approved else {
        panic!("应解析成功：{approved:?}");
    };
    assert_eq!(approved.status, TeamRequestStatus::Approved);
    assert_eq!(approved.resolved_at_ms, Some(T0 + 10));
    let duplicate = repositories
        .team_requests
        .resolve_request(
            &shutdown.id,
            TeamRequestStatus::Rejected,
            Some("改主意".to_owned()),
            T0 + 20,
        )
        .await
        .expect("重复解析");
    assert!(matches!(
        duplicate,
        TeamRequestResolution::AlreadyResolved(ref row)
            if row.status == TeamRequestStatus::Approved && row.resolution.is_none()
    ));

    let rejected = repositories
        .team_requests
        .resolve_request(
            &plan.id,
            TeamRequestStatus::Rejected,
            Some("补充测试".to_owned()),
            T0 + 20,
        )
        .await
        .expect("拒绝计划");
    assert!(matches!(
        rejected,
        TeamRequestResolution::Resolved(row)
            if row.status == TeamRequestStatus::Rejected
                && row.resolution.as_deref() == Some("补充测试")
    ));

    let mut expiring = shutdown_draft();
    expiring.target_session_id = alice.clone();
    expiring.created_at_ms = T0;
    expiring.expires_at_ms = Some(T0 + 50);
    let TeamRequestInsert::Created(expiring) = repositories
        .team_requests
        .create_request(expiring)
        .await
        .expect("创建会过期的请求")
    else {
        panic!("创建过期测试请求失败");
    };
    let expired = repositories
        .team_requests
        .resolve_request(&expiring.id, TeamRequestStatus::Approved, None, T0 + 100)
        .await
        .expect("过期解析");
    assert!(matches!(
        expired,
        TeamRequestResolution::Expired(row) if row.status == TeamRequestStatus::Expired
    ));

    let invalid = repositories
        .team_requests
        .create_request(TeamRequestDraft {
            target_session_id: "missing-session".to_owned(),
            target_name: "missing".to_owned(),
            ..shutdown_draft()
        })
        .await
        .expect_err("非团队会话必须拒绝");
    assert!(matches!(invalid, StoreError::InvalidData(_)));

    let TeamRequestInsert::Created(pending) = repositories
        .team_requests
        .create_request(plan_draft())
        .await
        .expect("创建待取消请求")
    else {
        panic!("创建待取消请求失败");
    };
    assert_eq!(
        repositories
            .team_requests
            .cancel_pending_requests(&lead, "团队关闭", T0 + 200)
            .await
            .expect("取消 pending"),
        1
    );
    let cancelled = repositories
        .team_requests
        .get_request(&pending.id)
        .await
        .expect("读取请求")
        .expect("请求存在");
    assert_eq!(cancelled.status, TeamRequestStatus::Cancelled);
    assert_eq!(cancelled.resolution.as_deref(), Some("团队关闭"));

    drop(repositories);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重开数据库")
        .repositories();
    let persisted = reopened
        .team_requests
        .list_requests(&lead, 20)
        .await
        .expect("列出请求");
    assert_eq!(persisted.len(), 4);
    assert!(persisted.iter().any(|row| row.id == shutdown.id));
    assert!(persisted.iter().any(|row| row.id == plan.id));
}
