//! Agent Teams 运行时测试：持久队友初始轮、邮箱唤醒与忙碌 lead 延迟投递。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::subagent_support::{request_text, wait_until};
use common::team_support::{
    case_with_routes, messages_of, settings_with, shutdown_and_wait, wait_for_member_status,
    wait_for_message_count,
};
use oc_core::harness::team::{
    TeamMemberStatus, TeamMessageKind, TeamSendRequest, TeamSettings, TeamSpawnRequest,
};
use oc_protocol::{MessageRole, tools};

#[tokio::test]
async fn spawn_runs_initial_turn_and_wakes_lead_with_result() {
    let case = case_with_routes(
        "oc-team-spawn",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-ALPHA-MARK", final_response("RESULT-ALPHA-MARK")),
            ("RESULT-ALPHA-MARK", final_response("LEAD-ACK-ALPHA")),
        ],
    )
    .await;
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-ALPHA-MARK".to_owned(),
        })
        .await
        .expect("创建队友");
    assert_eq!(member.name, "alice");
    assert_eq!(member.status, TeamMemberStatus::Running);
    let child = case
        .repositories
        .sessions
        .get_session(&member.session_id)
        .await
        .expect("读取子会话")
        .expect("子会话存在");
    assert_eq!(
        child.parent_session_id.as_deref(),
        Some(case.lead_session_id.as_str())
    );
    assert_eq!(child.delegation_depth, 1);

    wait_for_message_count(&case.repositories, &case.lead_session_id, 2).await;
    wait_for_message_count(&case.repositories, &member.session_id, 2).await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let lead_messages = messages_of(&case, &case.lead_session_id).await;
    assert_eq!(lead_messages[0].role, MessageRole::User);
    assert!(lead_messages[0].content.contains("不是用户实时输入"));
    assert!(lead_messages[0].content.contains("<teammate-message"));
    assert!(lead_messages[0].content.contains("from=\"alice\""));
    assert!(lead_messages[0].content.contains("kind=\"result\""));
    assert!(lead_messages[0].content.contains("RESULT-ALPHA-MARK"));
    assert_eq!(lead_messages[1].role, MessageRole::Assistant);
    assert_eq!(lead_messages[1].content, "LEAD-ACK-ALPHA");

    let teammate_messages = messages_of(&case, &member.session_id).await;
    assert_eq!(teammate_messages[0].role, MessageRole::User);
    assert!(teammate_messages[0].content.contains("TASK-ALPHA-MARK"));
    assert!(teammate_messages[0].content.contains("你是团队成员 alice"));
    assert_eq!(teammate_messages[1].role, MessageRole::Assistant);
    assert_eq!(teammate_messages[1].content, "RESULT-ALPHA-MARK");

    let teammate_request = case
        .provider
        .requests()
        .into_iter()
        .find(|request| request_text(request).contains("TASK-ALPHA-MARK"))
        .expect("teammate 请求已记录");
    let tool_names: Vec<&str> = teammate_request
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    for kept in [
        tools::SEND_MESSAGE,
        tools::CHECK_INBOX,
        tools::TEAM_LIST,
        tools::TASK_CREATE,
        tools::READ_FILE,
    ] {
        assert!(tool_names.contains(&kept), "teammate 缺少工具 {kept}");
    }
    for excluded in [tools::SPAWN_TEAMMATE, tools::SUBAGENT, tools::CRON_CREATE] {
        assert!(
            !tool_names.contains(&excluded),
            "teammate 不应看到工具 {excluded}"
        );
    }

    let roster = case
        .manager
        .roster(&case.lead_session_id)
        .await
        .expect("roster");
    assert_eq!(roster.team.name, "test");
    assert_eq!(roster.members.len(), 1);
    assert_eq!(roster.members[0].name, "alice");
    assert_eq!(roster.members[0].role, "backend");

    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn send_message_wakes_idle_teammate_for_next_turn() {
    let case = case_with_routes(
        "oc-team-followup",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-FOLLOW-INIT", final_response("RESULT-FOLLOW-ONE")),
            ("RESULT-FOLLOW-ONE", final_response("LEAD-ACK-ONE")),
            ("SECOND-STEP-MARK", final_response("RESULT-FOLLOW-TWO")),
            ("RESULT-FOLLOW-TWO", final_response("LEAD-ACK-TWO")),
        ],
    )
    .await;
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-FOLLOW-INIT".to_owned(),
        })
        .await
        .expect("创建队友");
    wait_for_message_count(&case.repositories, &case.lead_session_id, 2).await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let receipt = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: case.lead_session_id.clone(),
            to: "alice".to_owned(),
            content: "请继续 SECOND-STEP-MARK".to_owned(),
        })
        .await
        .expect("发送消息");
    assert_eq!(receipt.recipients, vec!["alice".to_owned()]);

    wait_for_message_count(&case.repositories, &member.session_id, 4).await;
    wait_for_message_count(&case.repositories, &case.lead_session_id, 4).await;
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let teammate_messages = messages_of(&case, &member.session_id).await;
    assert_eq!(teammate_messages[2].role, MessageRole::User);
    assert!(teammate_messages[2].content.contains("不是用户实时输入"));
    assert!(teammate_messages[2].content.contains("<teammate-message"));
    assert!(teammate_messages[2].content.contains("from=\"lead\""));
    assert!(teammate_messages[2].content.contains("kind=\"message\""));
    assert!(teammate_messages[2].content.contains("SECOND-STEP-MARK"));
    assert_eq!(teammate_messages[3].role, MessageRole::Assistant);
    assert_eq!(teammate_messages[3].content, "RESULT-FOLLOW-TWO");

    let lead_messages = messages_of(&case, &case.lead_session_id).await;
    assert!(lead_messages[2].content.contains("RESULT-FOLLOW-TWO"));
    assert_eq!(lead_messages[3].content, "LEAD-ACK-TWO");
    shutdown_and_wait(&case).await;
}

#[tokio::test]
async fn busy_lead_queues_result_until_current_turn_ends() {
    let case = case_with_routes(
        "oc-team-busy-lead",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-BLOCK-MARK", final_response("RESULT-BLOCK-MARK")),
            ("RESULT-BLOCK-MARK", final_response("LEAD-ACK-BLOCK")),
        ],
    )
    .await;
    let release = Arc::new(tokio::sync::Notify::new());
    case.provider
        .block_on("TASK-BLOCK-MARK", Arc::clone(&release));
    case.manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-BLOCK-MARK".to_owned(),
        })
        .await
        .expect("创建队友");
    let provider = Arc::clone(&case.provider);
    wait_until(3_000, || {
        let provider = Arc::clone(&provider);
        async move {
            provider
                .requests()
                .iter()
                .any(|request| request_text(request).contains("TASK-BLOCK-MARK"))
        }
    })
    .await;

    let (_cancel, guard) = case
        .turns
        .try_start(&case.lead_session_id)
        .expect("占住 lead");
    release.notify_one();
    let repositories = case.repositories.clone();
    let lead_session_id = case.lead_session_id.clone();
    wait_until(3_000, || {
        let repositories = repositories.clone();
        let lead_session_id = lead_session_id.clone();
        async move {
            repositories
                .team
                .list_messages(&lead_session_id, 10)
                .await
                .map(|messages| {
                    messages.iter().any(|message| {
                        message.kind == TeamMessageKind::Result
                            && message.content.contains("RESULT-BLOCK-MARK")
                            && message.delivered_at_ms.is_none()
                    })
                })
                .unwrap_or(false)
        }
    })
    .await;
    assert!(
        messages_of(&case, &case.lead_session_id).await.is_empty(),
        "lead 忙碌时不得提前注入消息"
    );

    drop(guard);
    wait_for_message_count(&case.repositories, &case.lead_session_id, 2).await;
    let lead_messages = messages_of(&case, &case.lead_session_id).await;
    assert!(lead_messages[0].content.contains("RESULT-BLOCK-MARK"));
    assert_eq!(lead_messages[1].content, "LEAD-ACK-BLOCK");
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;
    shutdown_and_wait(&case).await;
}
