//! Cron 工具与装配测试：工具注册/禁用、会话隔离、参数校验与默认策略。

mod common;

use std::sync::Arc;

use common::cron_support::extra_session;
use common::subagent_support::{harness_for, tool_context};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, CronSettings, Harness, HarnessSettings, MockProvider, PolicyAction,
    PolicyEvaluator, PolicyInput, PolicyScope, RulePolicyEvaluator, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, tools};
use serde_json::json;

#[tokio::test]
async fn harness_registers_cron_tools_and_isolates_sessions() {
    let root = temp_root("oc-cron-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = HarnessSettings::default();
    let harness = harness_for(
        Arc::new(MockProvider::new(Vec::new())),
        settings.clone(),
        &repositories,
    )
    .await;
    let names = harness.tools.names();
    for expected in [tools::CRON_CREATE, tools::CRON_LIST, tools::CRON_DELETE] {
        assert!(
            names.iter().any(|name| name == expected),
            "缺少工具 {expected}"
        );
    }

    let (context, _cancel_tx) = tool_context(&root, Some(&session_id), Arc::new(settings.clone()));
    let create = harness
        .tools
        .get(tools::CRON_CREATE)
        .expect("注册 cron_create");
    let created = create
        .execute(
            &context,
            json!({
                "cron": "* * * * *",
                "prompt": "汇总今日变更",
                "timezone": "UTC",
                "name": "日报"
            }),
        )
        .await
        .expect("执行 cron_create");
    assert!(!created.is_error, "创建失败：{}", created.content);
    assert!(created.content.contains("id="));
    assert!(created.content.contains("下次触发："));
    assert!(created.content.contains("timezone=UTC"));

    let schedules = repositories
        .cron
        .list_schedules(&session_id)
        .await
        .expect("读取调度");
    assert_eq!(schedules.len(), 1);
    let schedule_id = schedules[0].id.clone();
    assert_eq!(schedules[0].name, "日报");
    assert_eq!(schedules[0].timezone, "UTC");

    let list = harness.tools.get(tools::CRON_LIST).expect("注册 cron_list");
    let listed = list
        .execute(&context, json!({}))
        .await
        .expect("执行 cron_list");
    assert!(!listed.is_error);
    assert!(listed.content.contains(&schedule_id));
    assert!(listed.content.contains("汇总今日变更"));

    let other_session = extra_session(&repositories).await;
    let (other_context, _other_cancel) =
        tool_context(&root, Some(&other_session), Arc::new(settings.clone()));
    let other_list = list
        .execute(&other_context, json!({}))
        .await
        .expect("跨会话 list");
    assert_eq!(other_list.content, "当前会话没有定时任务");

    let delete = harness
        .tools
        .get(tools::CRON_DELETE)
        .expect("注册 cron_delete");
    let denied = delete
        .execute(&other_context, json!({"id": schedule_id}))
        .await
        .expect("跨会话删除");
    assert!(denied.is_error, "跨会话删除必须返回错误提示");
    assert!(
        repositories
            .cron
            .get_schedule(&schedule_id)
            .await
            .expect("读取")
            .is_some()
    );

    let deleted = delete
        .execute(&context, json!({"id": schedule_id}))
        .await
        .expect("所有者删除");
    assert!(!deleted.is_error, "删除失败：{}", deleted.content);
    assert!(
        repositories
            .cron
            .list_schedules(&session_id)
            .await
            .expect("列举")
            .is_empty()
    );
}

#[tokio::test]
async fn cron_tool_arguments_are_validated() {
    let root = temp_root("oc-cron-tool-validation");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = HarnessSettings::default();
    let harness = harness_for(
        Arc::new(MockProvider::new(Vec::new())),
        settings.clone(),
        &repositories,
    )
    .await;
    let (context, _cancel_tx) = tool_context(&root, Some(&session_id), Arc::new(settings));
    let create = harness
        .tools
        .get(tools::CRON_CREATE)
        .expect("注册 cron_create");

    for arguments in [
        json!({"cron": "* * * * *", "prompt": "   "}),
        json!({"cron": "0 9 * *", "prompt": "任务"}),
        json!({"cron": "* * * * *", "prompt": "任务", "timezone": "Not/AZone"}),
        json!({"cron": "* * * * *", "prompt": "任务", "name": "x".repeat(121)}),
    ] {
        let error = create
            .execute(&context, arguments)
            .await
            .expect_err("非法参数必须拒绝");
        assert!(
            error.to_string().contains("工具参数无效"),
            "应归类为参数错误：{error}"
        );
    }

    let (missing_context, _missing_cancel) =
        tool_context(&root, None, Arc::new(HarnessSettings::default()));
    let missing = create
        .execute(
            &missing_context,
            json!({"cron": "* * * * *", "prompt": "任务"}),
        )
        .await
        .expect_err("缺少会话上下文必须拒绝");
    assert!(missing.to_string().contains("会话上下文"));
}

#[tokio::test]
async fn cron_tools_are_not_registered_or_executed_when_disabled() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let settings = HarnessSettings {
        cron: CronSettings {
            enabled: false,
            ..CronSettings::default()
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
    for name in [tools::CRON_CREATE, tools::CRON_LIST, tools::CRON_DELETE] {
        assert!(harness.tools.get(name).is_none(), "禁用时不得注册 {name}");
    }
    let report = harness.cron.tick().await.expect("禁用 tick");
    assert_eq!(report.claimed, 0);
    assert_eq!(report.expired, 0);
}

#[test]
fn default_policy_requires_approval_for_create_and_allows_management() {
    let evaluator = RulePolicyEvaluator::new(default_code_rules());
    let scope = PolicyScope::default();
    for (tool, risk, expected) in [
        (tools::CRON_CREATE, ApprovalRisk::Medium, PolicyAction::Ask),
        (tools::CRON_LIST, ApprovalRisk::Low, PolicyAction::Allow),
        (tools::CRON_DELETE, ApprovalRisk::Low, PolicyAction::Allow),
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
