//! Agent Teams 装配与工具测试：注册/禁用、默认策略、参数校验与会话约束。

mod common;

use std::sync::Arc;

use common::harness_support::final_response;
use common::subagent_support::tool_context;
use common::team_support::{case_with_routes, shutdown_and_wait};
use oc_core::SqliteDatabase;
use oc_core::harness::team::{TeamError, TeamSettings, TeamSpawnRequest};
use oc_core::harness::{
    AutoApprovalGateway, Harness, HarnessSettings, MockProvider, PolicyAction, PolicyEvaluator,
    PolicyInput, PolicyScope, RulePolicyEvaluator, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, tools};
use serde_json::json;

#[tokio::test]
async fn harness_registers_team_tools_and_default_policy() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let harness = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    for name in [
        tools::SPAWN_TEAMMATE,
        tools::SEND_MESSAGE,
        tools::CHECK_INBOX,
        tools::TEAM_LIST,
        tools::SHUTDOWN_TEAMMATE,
        tools::SHUTDOWN_RESPONSE,
        tools::SUBMIT_PLAN,
        tools::PLAN_APPROVAL_RESPONSE,
    ] {
        assert!(
            harness.tools.get(name).is_some(),
            "默认配置应注册团队工具 {name}"
        );
    }
    let evaluator = RulePolicyEvaluator::new(default_code_rules());
    let scope = PolicyScope::default();
    for (tool, risk, expected) in [
        (
            tools::SPAWN_TEAMMATE,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
        (tools::SEND_MESSAGE, ApprovalRisk::Low, PolicyAction::Allow),
        (tools::CHECK_INBOX, ApprovalRisk::Low, PolicyAction::Allow),
        (tools::TEAM_LIST, ApprovalRisk::Low, PolicyAction::Allow),
        (
            tools::SHUTDOWN_TEAMMATE,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
        (
            tools::SHUTDOWN_RESPONSE,
            ApprovalRisk::Low,
            PolicyAction::Allow,
        ),
        (tools::SUBMIT_PLAN, ApprovalRisk::Low, PolicyAction::Allow),
        (
            tools::PLAN_APPROVAL_RESPONSE,
            ApprovalRisk::Low,
            PolicyAction::Allow,
        ),
    ] {
        let decision = evaluator.evaluate(&PolicyInput::new(
            tool,
            risk,
            json!({}),
            std::path::PathBuf::from("."),
            scope.clone(),
        ));
        assert_eq!(decision.action, expected, "工具 {tool} 默认策略不符");
    }
}

#[tokio::test]
async fn disabled_team_does_not_register_tools_or_spawn() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let settings = HarnessSettings {
        team: TeamSettings {
            enabled: false,
            ..TeamSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    for name in [
        tools::SPAWN_TEAMMATE,
        tools::SEND_MESSAGE,
        tools::CHECK_INBOX,
        tools::TEAM_LIST,
        tools::SHUTDOWN_TEAMMATE,
        tools::SHUTDOWN_RESPONSE,
        tools::SUBMIT_PLAN,
        tools::PLAN_APPROVAL_RESPONSE,
    ] {
        assert!(harness.tools.get(name).is_none(), "禁用时不得注册 {name}");
    }
    let error = harness
        .team
        .spawn(TeamSpawnRequest {
            lead_session_id: "missing".to_owned(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: "task".to_owned(),
        })
        .await
        .expect_err("禁用时不可创建队友");
    assert_eq!(error, TeamError::Disabled);
}

#[tokio::test]
async fn team_tools_execute_against_current_team_and_validate_inputs() {
    let case = case_with_routes(
        "oc-team-tools",
        HarnessSettings::default(),
        vec![
            ("TASK-TOOL-MARK", final_response("RESULT-TOOL-MARK")),
            ("RESULT-TOOL-MARK", final_response("LEAD-TOOL-ACK")),
        ],
    )
    .await;
    let (context, _cancel) = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::clone(&case.settings),
    );
    let spawn = case
        .tools
        .get(tools::SPAWN_TEAMMATE)
        .expect("注册 spawn_teammate");
    let created = spawn
        .execute(
            &context,
            json!({
                "name": "alice",
                "role": "backend",
                "prompt": "请完成 TASK-TOOL-MARK"
            }),
        )
        .await
        .expect("执行 spawn_teammate");
    assert!(!created.is_error, "创建失败：{}", created.content);
    assert!(created.content.contains("已创建队友：name=alice"));
    assert!(created.content.contains("session_id="));

    let duplicate = spawn
        .execute(
            &context,
            json!({
                "name": "alice",
                "role": "backend",
                "prompt": "重复"
            }),
        )
        .await
        .expect_err("重名必须拒绝");
    assert!(duplicate.to_string().contains("工具参数无效"));

    let list = case.tools.get(tools::TEAM_LIST).expect("注册 team_list");
    let roster = list
        .execute(&context, json!({}))
        .await
        .expect("执行 team_list");
    assert!(!roster.is_error);
    assert!(roster.content.contains("alice"));
    assert!(roster.content.contains("backend"));
    assert!(roster.content.contains(&case.lead_session_id));

    let send = case
        .tools
        .get(tools::SEND_MESSAGE)
        .expect("注册 send_message");
    let sent = send
        .execute(&context, json!({"to": "alice", "content": "看板消息"}))
        .await
        .expect("发送消息");
    assert!(!sent.is_error, "发送失败：{}", sent.content);
    assert!(sent.content.contains("to=alice"));
    let self_sent = send
        .execute(&context, json!({"to": "lead", "content": "自己"}))
        .await
        .expect_err("不能给自己发消息");
    assert!(self_sent.to_string().contains("工具参数无效"));

    let inbox = case
        .tools
        .get(tools::CHECK_INBOX)
        .expect("注册 check_inbox");
    let empty = inbox
        .execute(&context, json!({}))
        .await
        .expect("读取 lead 邮箱");
    assert!(!empty.is_error);

    let alice_session = case
        .repositories
        .team
        .list_members(&case.lead_session_id)
        .await
        .expect("读取成员")
        .first()
        .expect("存在 alice")
        .session_id
        .clone();
    let (alice_context, _alice_cancel) =
        tool_context(&case.root, Some(&alice_session), Arc::clone(&case.settings));
    let nested = spawn
        .execute(
            &alice_context,
            json!({
                "name": "bob",
                "role": "backend",
                "prompt": "不应允许"
            }),
        )
        .await
        .expect_err("teammate 不能创建队友");
    assert!(nested.to_string().contains("工具参数无效"));

    shutdown_and_wait(&case).await;
}
