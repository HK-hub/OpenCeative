//! Agent Teams 校验与生命周期测试：命名、配额、身份与关闭后的消息约束。

mod common;

use common::harness_support::final_response;
use common::team_support::{
    case_with_routes, settings_with, shutdown_and_wait, wait_for_member_status,
};
use oc_core::harness::team::{
    TeamError, TeamMemberStatus, TeamSendRequest, TeamSettings, TeamSpawnRequest,
};

#[tokio::test]
async fn spawn_and_send_validate_identity_quota_and_lifecycle() {
    let case = case_with_routes(
        "oc-team-validation",
        settings_with(TeamSettings::default()),
        vec![
            ("TASK-VALID", final_response("RESULT-VALID")),
            ("RESULT-VALID", final_response("LEAD-VALID-ACK")),
        ],
    )
    .await;
    for (name, role, prompt, expected) in [
        ("lead", "backend", "task", "保留名称"),
        ("bad name", "backend", "task", "只能包含"),
        ("alice", "", "task", "role 不能为空"),
        ("alice", "backend", "   ", "prompt 不能为空"),
    ] {
        let error = case
            .manager
            .spawn(TeamSpawnRequest {
                lead_session_id: case.lead_session_id.clone(),
                name: name.to_owned(),
                role: role.to_owned(),
                prompt: prompt.to_owned(),
            })
            .await
            .expect_err("非法请求必须拒绝");
        assert!(
            error.to_string().contains(expected),
            "错误信息不符：{error}"
        );
    }
    let member = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-VALID".to_owned(),
        })
        .await
        .expect("创建 alice");
    let duplicate = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "重复".to_owned(),
        })
        .await
        .expect_err("重名必须拒绝");
    assert_eq!(duplicate, TeamError::NameTaken("alice".to_owned()));
    let nested = case
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: member.session_id.clone(),
            name: "bob".to_owned(),
            role: "backend".to_owned(),
            prompt: "不应允许".to_owned(),
        })
        .await
        .expect_err("只有顶层会话可创建团队");
    assert!(matches!(nested, TeamError::RootSessionRequired(_)));
    wait_for_member_status(
        &case.repositories,
        &case.lead_session_id,
        "alice",
        TeamMemberStatus::Idle,
    )
    .await;

    let unknown = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: case.lead_session_id.clone(),
            to: "missing".to_owned(),
            content: "x".to_owned(),
        })
        .await
        .expect_err("未知收件人");
    assert!(matches!(unknown, TeamError::UnknownRecipient(_)));
    let self_send = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: member.session_id.clone(),
            to: "alice".to_owned(),
            content: "x".to_owned(),
        })
        .await
        .expect_err("不能给自己发消息");
    assert_eq!(self_send, TeamError::CannotMessageSelf);
    shutdown_and_wait(&case).await;
    let inactive = case
        .manager
        .send_message(TeamSendRequest {
            sender_session_id: case.lead_session_id.clone(),
            to: "alice".to_owned(),
            content: "x".to_owned(),
        })
        .await
        .expect_err("非活跃成员");
    assert!(matches!(inactive, TeamError::MemberNotActive(_)));

    let limited = case_with_routes(
        "oc-team-limit",
        settings_with(TeamSettings {
            max_members: 1,
            ..TeamSettings::default()
        }),
        vec![
            ("TASK-LIMIT", final_response("RESULT-LIMIT")),
            ("RESULT-LIMIT", final_response("ACK-LIMIT")),
        ],
    )
    .await;
    limited
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: limited.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "请完成 TASK-LIMIT".to_owned(),
        })
        .await
        .expect("第一个成员");
    let error = limited
        .manager
        .spawn(TeamSpawnRequest {
            lead_session_id: limited.lead_session_id.clone(),
            name: "bob".to_owned(),
            role: "backend".to_owned(),
            prompt: "第二个成员".to_owned(),
        })
        .await
        .expect_err("超出成员上限");
    assert_eq!(error, TeamError::MemberLimit(1));
    shutdown_and_wait(&limited).await;
}
