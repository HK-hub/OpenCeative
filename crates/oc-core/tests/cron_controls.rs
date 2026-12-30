//! Cron 暂停/恢复集成测试：调度语义、幂等、终态拒绝、工具与 RPC。

mod common;

use std::sync::Arc;

use common::cron_support::{
    CRON_EVERY_MINUTE, MINUTE_MS, NOW_MS, case_with_responses, create_schedule, extra_session,
    settings_with,
};
use common::goal_support::call_rpc;
use common::harness_support::final_response;
use common::subagent_support::{harness_for, tool_context};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::harness::{CronError, CronSettings, CronStatus, HarnessSettings, MockProvider};
use oc_protocol::{CronControlParams, CronScheduleResult, JsonRpcErrorCode, methods, tools};
use serde_json::json;

#[tokio::test]
async fn pause_skips_ticks_and_resume_recomputes_next_run() {
    let case = case_with_responses(
        "oc-cron-pause",
        settings_with(CronSettings::default()),
        vec![final_response("定时任务已完成")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "汇总今日变更",
    )
    .await;
    assert_eq!(schedule.next_run_at_ms, Some(NOW_MS + MINUTE_MS));

    let paused = case
        .scheduler
        .pause(&case.session_id, &schedule.id)
        .await
        .expect("暂停成功");
    assert_eq!(paused.status, CronStatus::Paused);
    assert_eq!(paused.next_run_at_ms, None);
    let paused_again = case
        .scheduler
        .pause(&case.session_id, &schedule.id)
        .await
        .expect("重复暂停幂等");
    assert_eq!(paused_again.status, CronStatus::Paused);

    case.clock.advance_ms(2 * MINUTE_MS);
    let report = case.scheduler.tick().await.expect("暂停期间 tick");
    assert_eq!(report.claimed, 0, "暂停任务不应被调度");

    let resumed = case
        .scheduler
        .resume(&case.session_id, &schedule.id)
        .await
        .expect("恢复成功");
    assert_eq!(resumed.status, CronStatus::Active);
    assert_eq!(
        resumed.next_run_at_ms,
        Some(NOW_MS + 3 * MINUTE_MS),
        "恢复必须从当前时间重新计算下一次触发"
    );
    let resumed_again = case
        .scheduler
        .resume(&case.session_id, &schedule.id)
        .await
        .expect("重复恢复幂等");
    assert_eq!(resumed_again.status, CronStatus::Active);

    case.clock.advance_ms(MINUTE_MS);
    let report = case.scheduler.tick().await.expect("恢复后 tick");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.succeeded, 1);
}

#[tokio::test]
async fn pause_and_resume_reject_terminal_and_foreign_schedules() {
    let case = case_with_responses(
        "oc-cron-pause-state",
        settings_with(CronSettings::default()),
        vec![final_response("完成")],
    )
    .await;
    let one_off = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        false,
        "一次性任务",
    )
    .await;
    case.clock.advance_ms(MINUTE_MS);
    case.scheduler.tick().await.expect("执行一次性任务");
    let done = case
        .repositories
        .cron
        .get_schedule(&one_off.id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(done.status, CronStatus::Done);
    assert!(matches!(
        case.scheduler.pause(&case.session_id, &one_off.id).await,
        Err(CronError::InvalidState(_))
    ));
    assert!(matches!(
        case.scheduler.resume(&case.session_id, &one_off.id).await,
        Err(CronError::InvalidState(_))
    ));

    let active = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "活跃任务",
    )
    .await;
    let other_session = extra_session(&case.repositories).await;
    assert!(matches!(
        case.scheduler.pause(&other_session, &active.id).await,
        Err(CronError::NotFound(_))
    ));
    assert!(matches!(
        case.scheduler.resume(&other_session, &active.id).await,
        Err(CronError::NotFound(_))
    ));
}

#[tokio::test]
async fn cron_pause_resume_tools_and_rpc_flow() {
    let root = temp_root("oc-cron-control-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = HarnessSettings::default();
    let harness = harness_for(
        Arc::new(MockProvider::new(Vec::new())),
        settings.clone(),
        &repositories,
    )
    .await;
    let names = harness.tools.names();
    for expected in [tools::CRON_PAUSE, tools::CRON_RESUME] {
        assert!(names.iter().any(|name| name == expected), "缺少 {expected}");
    }
    let (context, _cancel) = tool_context(&root, Some(&session_id), Arc::new(settings));
    let created = harness
        .tools
        .get(tools::CRON_CREATE)
        .expect("cron_create")
        .execute(
            &context,
            json!({"cron": "* * * * *", "prompt": "汇总", "timezone": "UTC", "name": "日报"}),
        )
        .await
        .expect("创建任务");
    assert!(!created.is_error, "{}", created.content);
    let schedules = repositories
        .cron
        .list_schedules(&session_id)
        .await
        .expect("读取调度");
    let schedule_id = schedules[0].id.clone();

    let pause = harness.tools.get(tools::CRON_PAUSE).expect("cron_pause");
    let paused = pause
        .execute(&context, json!({"id": schedule_id}))
        .await
        .expect("执行暂停");
    assert!(!paused.is_error, "{}", paused.content);
    assert!(paused.content.contains("已暂停"));
    assert_eq!(
        repositories
            .cron
            .get_schedule(&schedule_id)
            .await
            .expect("读取")
            .expect("存在")
            .status,
        CronStatus::Paused
    );
    let resume = harness.tools.get(tools::CRON_RESUME).expect("cron_resume");
    let resumed = resume
        .execute(&context, json!({"id": schedule_id}))
        .await
        .expect("执行恢复");
    assert!(!resumed.is_error, "{}", resumed.content);
    assert!(resumed.content.contains("已恢复"));
    assert_eq!(
        repositories
            .cron
            .get_schedule(&schedule_id)
            .await
            .expect("读取")
            .expect("存在")
            .status,
        CronStatus::Active
    );

    let other_session = extra_session(&repositories).await;
    let (other_context, _other_cancel) = tool_context(
        &root,
        Some(&other_session),
        Arc::new(HarnessSettings::default()),
    );
    let denied = pause
        .execute(&other_context, json!({"id": schedule_id}))
        .await
        .expect("跨会话暂停");
    assert!(denied.is_error);

    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let paused_response = call_rpc(
        &service,
        &mut state,
        1,
        methods::CRON_PAUSE,
        serde_json::to_value(CronControlParams {
            session_id: session_id.clone(),
            schedule_id: schedule_id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let paused_result: CronScheduleResult =
        serde_json::from_value(paused_response.result.expect("结果")).expect("解析结果");
    assert_eq!(paused_result.schedule.status, "paused");

    let resumed_response = call_rpc(
        &service,
        &mut state,
        2,
        methods::CRON_RESUME,
        serde_json::to_value(CronControlParams {
            session_id: session_id.clone(),
            schedule_id: schedule_id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let resumed_result: CronScheduleResult =
        serde_json::from_value(resumed_response.result.expect("结果")).expect("解析结果");
    assert_eq!(resumed_result.schedule.status, "active");

    let missing = call_rpc(
        &service,
        &mut state,
        3,
        methods::CRON_PAUSE,
        serde_json::to_value(CronControlParams {
            session_id,
            schedule_id: "missing".to_owned(),
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        missing.error.expect("应返回 NOT_FOUND").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}
