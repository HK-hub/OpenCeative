//! Cron 更新与无人值守审批策略测试：调度更新、CAS 重算、工具与网关策略。

mod common;

use std::sync::Arc;

use common::cron_support::{
    CRON_EVERY_MINUTE, MINUTE_MS, case_with_responses, create_schedule, settings_with,
};
use common::harness_support::final_response;
use common::subagent_support::tool_context;
use common::temp_root;
use oc_core::harness::tools::CronUpdateTool;
use oc_core::harness::{
    Clock, CronError, CronSettings, CronStatus, CronUpdateRequest, HarnessSettings, Tool,
};
use oc_protocol::tools;
use serde_json::json;

#[tokio::test]
async fn scheduler_update_recomputes_next_run_and_respects_state() {
    let case = case_with_responses(
        "oc-cron-update",
        settings_with(CronSettings::default()),
        vec![final_response("完成")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "旧提示词",
    )
    .await;
    let updated = case
        .scheduler
        .update(CronUpdateRequest {
            session_id: case.session_id.clone(),
            schedule_id: schedule.id.clone(),
            cron: Some("0 9 * * *".to_owned()),
            prompt: Some("新提示词：汇报晨间状态".to_owned()),
            recurring: Some(true),
            timezone: Some("Asia/Shanghai".to_owned()),
            name: Some("晨间状态".to_owned()),
        })
        .await
        .expect("更新成功");
    assert_eq!(updated.cron_expression, "0 9 * * *");
    assert_eq!(updated.timezone, "Asia/Shanghai");
    assert_eq!(updated.prompt, "新提示词：汇报晨间状态");
    assert_eq!(updated.name, "晨间状态");
    assert_eq!(updated.status, CronStatus::Active);
    assert!(
        updated.next_run_at_ms.expect("下一次触发") > case.clock.now_ms(),
        "更新后必须重算下一次触发"
    );
    assert!(
        matches!(
            case.scheduler
                .update(CronUpdateRequest {
                    session_id: case.session_id.clone(),
                    schedule_id: schedule.id.clone(),
                    cron: Some("not a cron".to_owned()),
                    prompt: None,
                    recurring: None,
                    timezone: None,
                    name: None,
                })
                .await,
            Err(CronError::InvalidCron(_))
        ),
        "非法表达式必须拒绝"
    );
    // 暂停态更新只改定义，不恢复调度。
    case.scheduler
        .pause(&case.session_id, &schedule.id)
        .await
        .expect("暂停");
    let paused = case
        .scheduler
        .update(CronUpdateRequest {
            session_id: case.session_id.clone(),
            schedule_id: schedule.id.clone(),
            cron: None,
            prompt: Some("暂停期间的新提示词".to_owned()),
            recurring: None,
            timezone: None,
            name: None,
        })
        .await
        .expect("暂停态更新");
    assert_eq!(paused.status, CronStatus::Paused);
    assert_eq!(paused.next_run_at_ms, None);

    // 一次性任务完成后不可修改。
    let once = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        false,
        "一次性任务",
    )
    .await;
    case.clock.advance_ms(MINUTE_MS);
    case.scheduler.tick().await.expect("执行一次性任务");
    assert!(
        matches!(
            case.scheduler
                .update(CronUpdateRequest {
                    session_id: case.session_id.clone(),
                    schedule_id: once.id.clone(),
                    cron: None,
                    prompt: Some("不应生效".to_owned()),
                    recurring: None,
                    timezone: None,
                    name: None,
                })
                .await,
            Err(CronError::InvalidState(_))
        ),
        "已完成任务必须拒绝更新"
    );
}

#[tokio::test]
async fn cron_update_tool_updates_owned_schedule() {
    let case = case_with_responses(
        "oc-cron-update-tool",
        settings_with(CronSettings::default()),
        vec![],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "工具旧提示词",
    )
    .await;
    let tool = CronUpdateTool::new(&case.scheduler);
    assert_eq!(tool.name(), tools::CRON_UPDATE);
    let root = temp_root("oc-cron-update-ctx");
    std::fs::create_dir_all(root.join("project")).expect("创建项目目录");
    let (context, _cancel) = tool_context(
        &root,
        Some(&case.session_id),
        Arc::new(HarnessSettings::default()),
    );
    let output = tool
        .execute(
            &context,
            json!({
                "id": schedule.id,
                "cron": "15 8 * * *",
                "prompt": "工具新提示词",
                "name": "工具更新"
            }),
        )
        .await
        .expect("工具执行");
    assert!(!output.is_error, "{}", output.content);
    assert!(
        output.content.contains("已更新定时任务"),
        "{}",
        output.content
    );
    let schedules = case.scheduler.list(&case.session_id).await.expect("列表");
    assert_eq!(schedules[0].cron_expression, "15 8 * * *");
    assert_eq!(schedules[0].prompt, "工具新提示词");
    assert_eq!(schedules[0].name, "工具更新");
}

#[test]
fn cron_settings_default_unattended_policy_is_deny() {
    let settings = CronSettings::default();
    assert_eq!(
        settings.unattended_approval,
        oc_core::harness::UnattendedApproval::Deny
    );
    assert_eq!(
        oc_core::harness::UnattendedApproval::parse("allow"),
        Some(oc_core::harness::UnattendedApproval::Allow)
    );
    assert_eq!(oc_core::harness::UnattendedApproval::parse("bogus"), None);
}
