//! Agent Teams 协作测试：共享任务板、check_inbox、点对点与广播消息。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::{tool_context, wait_until};
use common::team_support::{
    NOW_MS, case_with_routes, messages_of, settings_with, shutdown_and_wait,
    wait_for_member_status, wait_for_message_count,
};
use oc_core::harness::team::{
    TeamMemberStatus, TeamMessageDraft, TeamMessageKind, TeamMessagePriority, TeamSendRequest,
    TeamSettings, TeamSpawnRequest,
};
use oc_protocol::{MessageRole, tools};

#[tokio::test]
async fn teammate_task_tools_share_lead_board() {
    let case = case_with_routes(
        "oc-team-board",
        settings_with(TeamSettings::default()),
        vec![
            (
                "TASK-BOARD-MARK",
                tool_response(
                    "call-task-1",
                    tools::TASK_CREATE,
                    r#"{"subject":"共享任务","description":"from alice"}"#,
                ),
            ),
            ("TASK-BOARD-MARK", final_response("RESULT-BOARD-MARK")),
            ("RESULT-BOARD-MARK", final_response("LEAD-BOARD-ACK")),
        ],
    )
    .await;
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请处理 TASK-BOARD-MARK 并创建任务".to_owned(),
        })
        .await
        .expect("创建队友");
    let repositories = case.repositories.clone();
    let lead_session_id = case.lead_session_id.clone();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let lead_session_id = lead_session_id.clone();
        async move {
            repositories
                .tasks
                .list(&lead_session_id)
                .await
                .map(|tasks| !tasks.is_empty())
                .unwrap_or(false)
        }
    })
    .await;
    let lead_tasks = case
        .repositories
        .tasks
        .list(&case.lead_session_id)
        .await
        .expect("读取 lead 任务板");
    assert_eq!(lead_tasks.len(), 1);
    assert_eq!(lead_tasks[0].subject, "共享任务");
    assert!(
        case.repositories
            .tasks
            .list(&member.session_id)
            .await
            .expect("读取 teammate 任务板")
            .is_empty(),
        "teammate 不应写入自己的任务板"
    );
    wait_for_message_count(&case.repositories, &case.lead_session_id, 2).await;
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn check_inbox_consumes_pending_messages_once() {
    let case = case_with_routes(
        "oc-team-inbox",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-INBOX-MARK", final_response("RESULT-INBOX-MARK")),
            ("RESULT-INBOX-MARK", final_response("LEAD-INBOX-ACK")),
        ],
    )
    .await;
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-INBOX-MARK".to_owned(),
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
    case.repositories
        .team
        .enqueue_messages(vec![TeamMessageDraft {
            team_id: case.lead_session_id.clone(),
            sender_session_id: case.lead_session_id.clone(),
            sender_name: "lead".to_owned(),
            recipient_session_id: member.session_id.clone(),
            recipient_name: "alice".to_owned(),
            kind: TeamMessageKind::Message,
            priority: TeamMessagePriority::Lead,
            content: "INBOX-PULL-MARK".to_owned(),
            created_at_ms: NOW_MS,
        }])
        .await
        .expect("入队消息");
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&member.session_id),
        Arc::clone(&case.settings),
    );
    let tool = case
        .tools
        .get(tools::CHECK_INBOX)
        .expect("注册 check_inbox");
    let pulled = tool
        .execute(&context, serde_json::json!({}))
        .await
        .expect("执行 check_inbox");
    assert!(!pulled.is_error);
    assert!(pulled.content.contains("INBOX-PULL-MARK"));
    let second = tool
        .execute(&context, serde_json::json!({}))
        .await
        .expect("再次执行 check_inbox");
    assert_eq!(second.content, "收件箱为空");
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn peer_and_broadcast_messages_route_to_team_mailboxes() {
    let case = case_with_routes(
        "oc-team-peer-broadcast",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-PEER-A", final_response("RESULT-PEER-A")),
            ("TASK-PEER-B", final_response("RESULT-PEER-B")),
            ("PEER-ONLY-MARK", final_response("PEER-REPLY-MARK")),
            ("BROADCAST-ONLY-MARK", final_response("BCAST-REPLY-1")),
            ("BROADCAST-ONLY-MARK", final_response("BCAST-REPLY-2")),
            ("PEER-REPLY-MARK", final_response("LEAD-FINAL-ACK")),
        ],
    )
    .await;
    let (_cancel, lead_guard) = case
        .turns
        .try_start(&case.lead_session_id)
        .expect("暂时占住 lead");
    let alice = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-PEER-A".to_owned(),
        })
        .await
        .expect("创建 alice");
    let bob = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "bob".to_owned(),
            role: "tester".to_owned(),
            prompt: "请完成 TASK-PEER-B".to_owned(),
        })
        .await
        .expect("创建 bob");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "bob",
        TeamMemberStatus::Idle,
    )
    .await;

    let peer = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: alice.session_id.clone(),
            to: "bob".to_owned(),
            content: "PEER-ONLY-MARK".to_owned(),
        })
        .await
        .expect("发送点对点消息");
    assert_eq!(peer.recipients, vec!["bob".to_owned()]);
    wait_for_message_count(&case.repositories, &bob.session_id, 4).await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "bob",
        TeamMemberStatus::Idle,
    )
    .await;
    let bob_messages = messages_of(&case, &bob.session_id).await;
    assert!(bob_messages[2].content.contains("from=\"alice\""));
    assert!(bob_messages[2].content.contains("PEER-ONLY-MARK"));
    assert_eq!(bob_messages[3].content, "PEER-REPLY-MARK");

    let broadcast = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: case.lead_session_id.clone(),
            to: "*".to_owned(),
            content: "BROADCAST-ONLY-MARK".to_owned(),
        })
        .await
        .expect("广播消息");
    assert_eq!(
        broadcast.recipients,
        vec!["alice".to_owned(), "bob".to_owned()]
    );
    wait_for_message_count(&case.repositories, &alice.session_id, 4).await;
    wait_for_message_count(&case.repositories, &bob.session_id, 6).await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "bob",
        TeamMemberStatus::Idle,
    )
    .await;
    for session_id in [&alice.session_id, &bob.session_id] {
        let messages = messages_of(&case, session_id).await;
        let last_user = messages
            .iter()
            .rev()
            .find(|message| message.role == MessageRole::User)
            .expect("广播用户消息");
        assert!(last_user.content.contains("from=\"lead\""));
        assert!(last_user.content.contains("BROADCAST-ONLY-MARK"));
    }
    let alice_messages = messages_of(&case, &alice.session_id).await;
    assert!(["BCAST-REPLY-1", "BCAST-REPLY-2"].contains(&alice_messages[3].content.as_str()));

    drop(lead_guard);
    wait_for_message_count(&case.repositories, &case.lead_session_id, 2).await;
    let lead_messages = messages_of(&case, &case.lead_session_id).await;
    assert_eq!(lead_messages[1].content, "LEAD-FINAL-ACK");
    shutdown_and_wait(&case).await;
}
