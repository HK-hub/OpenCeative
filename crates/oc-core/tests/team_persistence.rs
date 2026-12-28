//! Agent Teams 仓储契约测试：团队/成员配额与隔离、邮箱原子领取、状态与重启持久化。

mod common;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::SqliteDatabase;
use oc_core::harness::team::{
    TeamDraft, TeamMemberDraft, TeamMemberInsert, TeamMemberStatus, TeamMessageDraft,
    TeamMessageKind, TeamMessagePriority,
};

const T0: u64 = 10_000;

fn team_draft(lead_session_id: &str, project_id: &str) -> TeamDraft {
    TeamDraft {
        lead_session_id: lead_session_id.to_owned(),
        project_id: project_id.to_owned(),
        name: "demo team".to_owned(),
        created_at_ms: T0,
    }
}

async fn project_id_of(repositories: &Repositories, session_id: &str) -> String {
    repositories
        .sessions
        .get_session(session_id)
        .await
        .expect("读取会话")
        .expect("会话存在")
        .project_id
}

async fn child_session(repositories: &Repositories, lead_session_id: &str, name: &str) -> String {
    repositories
        .sessions
        .create_subagent_session(lead_session_id, format!("teammate: {name}"))
        .await
        .expect("创建子会话")
        .id
}

fn member_draft(
    session_id: &str,
    team_id: &str,
    name: &str,
    status: TeamMemberStatus,
) -> TeamMemberDraft {
    TeamMemberDraft {
        session_id: session_id.to_owned(),
        team_id: team_id.to_owned(),
        name: name.to_owned(),
        role: "backend".to_owned(),
        status,
        created_at_ms: T0,
    }
}

#[tokio::test]
async fn team_and_member_registration_enforces_identity_quota_and_names() {
    let root = temp_root("oc-team-persist-members");
    let (repositories, lead_session_id) = setup_session(&root).await;
    let project_id = project_id_of(&repositories, &lead_session_id).await;
    assert!(
        repositories
            .team
            .find_membership(&lead_session_id)
            .await
            .expect("查询")
            .is_none()
    );
    let first = repositories
        .team
        .ensure_team(team_draft(&lead_session_id, &project_id))
        .await
        .expect("创建团队");
    let second = repositories
        .team
        .ensure_team(team_draft(&lead_session_id, &project_id))
        .await
        .expect("幂等创建");
    assert_eq!(first, second);
    assert_eq!(first.lead_session_id, lead_session_id);

    let leadership = repositories
        .team
        .find_membership(&lead_session_id)
        .await
        .expect("查询 lead")
        .expect("lead 属于团队");
    assert!(leadership.member.is_none());

    let alice_session = child_session(&repositories, &lead_session_id, "alice").await;
    let alice = repositories
        .team
        .create_member(
            member_draft(
                &alice_session,
                &lead_session_id,
                "alice",
                TeamMemberStatus::Running,
            ),
            1,
        )
        .await
        .expect("注册成员");
    assert!(matches!(alice, TeamMemberInsert::Created(_)), "{alice:?}");

    let bob_session = child_session(&repositories, &lead_session_id, "bob").await;
    let duplicate = repositories
        .team
        .create_member(
            member_draft(
                &bob_session,
                &lead_session_id,
                "alice",
                TeamMemberStatus::Running,
            ),
            2,
        )
        .await
        .expect("重名校验");
    assert_eq!(duplicate, TeamMemberInsert::NameTaken("alice".to_owned()));

    let limited = repositories
        .team
        .create_member(
            member_draft(
                &bob_session,
                &lead_session_id,
                "bob",
                TeamMemberStatus::Running,
            ),
            1,
        )
        .await
        .expect("上限校验");
    assert_eq!(limited, TeamMemberInsert::LimitReached(1));

    let bob = repositories
        .team
        .create_member(
            member_draft(
                &bob_session,
                &lead_session_id,
                "bob",
                TeamMemberStatus::Running,
            ),
            2,
        )
        .await
        .expect("注册 bob");
    assert!(matches!(bob, TeamMemberInsert::Created(_)), "{bob:?}");
    let charlie_session = child_session(&repositories, &lead_session_id, "charlie").await;
    let over = repositories
        .team
        .create_member(
            member_draft(
                &charlie_session,
                &lead_session_id,
                "charlie",
                TeamMemberStatus::Running,
            ),
            2,
        )
        .await
        .expect("上限校验");
    assert_eq!(over, TeamMemberInsert::LimitReached(2));

    let membership = repositories
        .team
        .find_membership(&alice_session)
        .await
        .expect("查询成员")
        .expect("成员属于团队");
    assert_eq!(membership.team.lead_session_id, lead_session_id);
    assert_eq!(
        membership
            .member
            .as_ref()
            .map(|member| member.name.as_str()),
        Some("alice")
    );
    assert_eq!(
        repositories
            .team
            .list_members(&lead_session_id)
            .await
            .expect("列出成员")
            .len(),
        2
    );
    assert!(
        repositories
            .team
            .update_member_status(&alice_session, TeamMemberStatus::Idle, T0 + 1)
            .await
            .expect("更新状态")
    );
    let updated = repositories
        .team
        .get_member_by_name(&lead_session_id, "alice")
        .await
        .expect("按名称查询")
        .expect("存在");
    assert_eq!(updated.status, TeamMemberStatus::Idle);
    assert_eq!(updated.updated_at_ms, T0 + 1);
    assert!(
        !repositories
            .team
            .get_member_by_name(&lead_session_id, "missing")
            .await
            .expect("缺失成员")
            .is_some()
    );
}

#[tokio::test]
async fn mailbox_enqueue_and_claim_are_atomic_and_persistent() {
    let root = temp_root("oc-team-persist-mailbox");
    let (repositories, lead_session_id) = setup_session(&root).await;
    let project_id = project_id_of(&repositories, &lead_session_id).await;
    repositories
        .team
        .ensure_team(team_draft(&lead_session_id, &project_id))
        .await
        .expect("创建团队");
    let alice_session = child_session(&repositories, &lead_session_id, "alice").await;
    repositories
        .team
        .create_member(
            member_draft(
                &alice_session,
                &lead_session_id,
                "alice",
                TeamMemberStatus::Running,
            ),
            4,
        )
        .await
        .expect("注册成员");

    let messages = repositories
        .team
        .enqueue_messages(vec![
            message_draft(
                &lead_session_id,
                (&alice_session, "alice"),
                (&lead_session_id, "lead"),
                "first",
                T0,
            ),
            message_draft(
                &lead_session_id,
                (&alice_session, "alice"),
                (&lead_session_id, "lead"),
                "second",
                T0,
            ),
        ])
        .await
        .expect("入队");
    assert_eq!(messages.len(), 2);
    assert!(
        messages
            .iter()
            .all(|message| message.delivered_at_ms.is_none())
    );

    let first_claim = repositories
        .team
        .claim_pending_messages(&lead_session_id, 1, T0 + 10)
        .await
        .expect("首次领取");
    assert_eq!(first_claim.len(), 1);
    assert_eq!(first_claim[0].content, "first");
    assert_eq!(first_claim[0].delivered_at_ms, Some(T0 + 10));
    let second_claim = repositories
        .team
        .claim_pending_messages(&lead_session_id, 10, T0 + 20)
        .await
        .expect("二次领取");
    assert_eq!(second_claim.len(), 1);
    assert_eq!(second_claim[0].content, "second");
    assert_eq!(second_claim[0].delivered_at_ms, Some(T0 + 20));
    assert!(
        repositories
            .team
            .claim_pending_messages(&lead_session_id, 10, T0 + 30)
            .await
            .expect("重复领取")
            .is_empty()
    );
    let all = repositories
        .team
        .list_messages(&lead_session_id, 10)
        .await
        .expect("列出消息");
    assert_eq!(all.len(), 2);
    assert!(all.iter().all(|message| message.delivered_at_ms.is_some()));

    drop(repositories);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重开数据库")
        .repositories();
    let team = reopened
        .team
        .get_team(&lead_session_id)
        .await
        .expect("读取团队")
        .expect("团队持久化");
    assert_eq!(team.name, "demo team");
    assert_eq!(
        reopened
            .team
            .list_messages(&lead_session_id, 10)
            .await
            .expect("读取消息")
            .len(),
        2
    );
}

fn message_draft(
    team_id: &str,
    sender: (&str, &str),
    recipient: (&str, &str),
    content: &str,
    created_at_ms: u64,
) -> TeamMessageDraft {
    TeamMessageDraft {
        team_id: team_id.to_owned(),
        sender_session_id: sender.0.to_owned(),
        sender_name: sender.1.to_owned(),
        recipient_session_id: recipient.0.to_owned(),
        recipient_name: recipient.1.to_owned(),
        kind: TeamMessageKind::Message,
        priority: TeamMessagePriority::Peer,
        content: content.to_owned(),
        created_at_ms,
    }
}
