//! Cron 调度器行为测试：到期执行、忙碌跳过、一次性、TTL、补跑、配额、并发与失败。

mod common;

use std::sync::Arc;

use common::cron_support::{
    CRON_EVERY_MINUTE, CronCase, DAY_MS, MINUTE_MS, NOW_MS, case_with_provider,
    case_with_responses, create_schedule, extra_session, settings_with,
};
use common::harness_support::final_response;
use oc_core::harness::{
    ChatProvider, CronCreateRequest, CronError, CronOutcome, CronRunStatus, CronSettings,
    MockProvider, ProviderError,
};
use oc_protocol::MessageRole;

const PROMPT: &str = "汇总今日变更";

#[tokio::test]
async fn tick_executes_due_schedule_and_injects_framework_message() {
    let case = case_with_responses(
        "oc-cron-exec",
        settings_with(CronSettings::default()),
        vec![final_response("定时任务已完成")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    assert_eq!(schedule.next_run_at_ms, Some(NOW_MS + MINUTE_MS));

    let idle = case.scheduler.tick().await.expect("空闲 tick");
    assert_eq!(idle.claimed, 0);
    assert!(messages_of(&case).await.is_empty());

    case.clock.advance_ms(MINUTE_MS);
    let report = case.scheduler.tick().await.expect("执行 tick");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.succeeded, 1);
    assert!(!report.has_more_due);

    let updated = schedule_of(&case, &schedule.id).await;
    assert_eq!(updated.next_run_at_ms, Some(NOW_MS + 2 * MINUTE_MS));
    assert_eq!(updated.run_count, 1);
    assert_eq!(updated.last_run_at_ms, Some(NOW_MS + MINUTE_MS));
    assert_eq!(updated.last_outcome, Some(CronOutcome::Succeeded));
    assert_eq!(updated.last_error, None);

    let runs = runs_of(&case, &schedule.id).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, CronRunStatus::Succeeded);
    assert!(!runs[0].late);
    assert_eq!(runs[0].scheduled_for_ms, NOW_MS + MINUTE_MS);
    assert_eq!(runs[0].started_at_ms, NOW_MS + MINUTE_MS);
    assert_eq!(runs[0].finished_at_ms, Some(NOW_MS + MINUTE_MS));
    assert!(runs[0].turn_id.is_some() && runs[0].run_id.is_some());

    let messages = messages_of(&case).await;
    assert_eq!(messages.len(), 2, "注入消息 + 助手回复：{messages:?}");
    assert_eq!(messages[0].role, MessageRole::User);
    assert!(messages[0].content.contains("[harness]"));
    assert!(messages[0].content.contains("不是用户实时输入"));
    assert!(
        messages[0]
            .content
            .contains(&format!("<scheduled-task id=\"{}\"", schedule.id))
    );
    assert!(
        messages[0]
            .content
            .contains(&format!("scheduled_for_ms=\"{}\"", NOW_MS + MINUTE_MS))
    );
    assert!(messages[0].content.contains("late=\"false\""));
    assert!(messages[0].content.contains(PROMPT));
    assert_eq!(messages[1].role, MessageRole::Assistant);
    assert_eq!(messages[1].content, "定时任务已完成");

    let again = case.scheduler.tick().await.expect("重复 tick");
    assert_eq!(again.claimed, 0, "相同槽位不得重复执行");
    assert_eq!(runs_of(&case, &schedule.id).await.len(), 1);
}

#[tokio::test]
async fn busy_session_is_skipped_without_injecting_and_next_run_advances() {
    let case = case_with_responses(
        "oc-cron-busy",
        settings_with(CronSettings::default()),
        Vec::new(),
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    let (_cancel, guard) = case.turns.try_start(&case.session_id).expect("占用会话");
    case.clock.advance_ms(MINUTE_MS);

    let report = case.scheduler.tick().await.expect("忙碌 tick");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.skipped_busy, 1);
    assert_eq!(report.succeeded, 0);
    assert!(messages_of(&case).await.is_empty(), "忙碌不得注入消息");

    let runs = runs_of(&case, &schedule.id).await;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, CronRunStatus::SkippedBusy);
    assert_eq!(runs[0].turn_id, None);
    let updated = schedule_of(&case, &schedule.id).await;
    assert_eq!(updated.next_run_at_ms, Some(NOW_MS + 2 * MINUTE_MS));
    assert_eq!(updated.run_count, 0);
    assert_eq!(updated.last_run_at_ms, None);
    assert_eq!(updated.last_outcome, Some(CronOutcome::SkippedBusy));
    drop(guard);
}

#[tokio::test]
async fn one_shot_schedule_finishes_after_single_execution() {
    let case = case_with_responses(
        "oc-cron-one-shot",
        settings_with(CronSettings::default()),
        vec![final_response("一次性完成")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        false,
        PROMPT,
    )
    .await;
    assert_eq!(schedule.expires_at_ms, None);
    case.clock.advance_ms(MINUTE_MS);

    let report = case.scheduler.tick().await.expect("一次性 tick");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.succeeded, 1);
    let updated = schedule_of(&case, &schedule.id).await;
    assert_eq!(updated.status, oc_core::harness::CronStatus::Done);
    assert_eq!(updated.next_run_at_ms, None);
    assert_eq!(updated.last_outcome, Some(CronOutcome::Succeeded));

    case.clock.advance_ms(MINUTE_MS);
    let again = case.scheduler.tick().await.expect("再次 tick");
    assert_eq!(again.claimed, 0);
    assert_eq!(runs_of(&case, &schedule.id).await.len(), 1);
}

#[tokio::test]
async fn ttl_runs_last_valid_slot_and_expires_unrun_schedules() {
    let case = case_with_responses(
        "oc-cron-ttl",
        settings_with(CronSettings {
            max_age_days: 30,
            ..CronSettings::default()
        }),
        vec![final_response("补跑"), final_response("最后槽位")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    assert_eq!(schedule.expires_at_ms, Some(NOW_MS + 30 * DAY_MS));

    case.clock.advance_ms(30 * DAY_MS - 30_000);
    let first = case.scheduler.tick().await.expect("补跑 tick");
    assert_eq!(first.succeeded, 1);
    let active = schedule_of(&case, &schedule.id).await;
    assert_eq!(active.status, oc_core::harness::CronStatus::Active);
    assert_eq!(active.next_run_at_ms, Some(NOW_MS + 30 * DAY_MS));

    case.clock.advance_ms(30_000);
    let second = case.scheduler.tick().await.expect("最后槽位 tick");
    assert_eq!(second.succeeded, 1);
    let done = schedule_of(&case, &schedule.id).await;
    assert_eq!(done.status, oc_core::harness::CronStatus::Done);
    assert_eq!(done.next_run_at_ms, None);
    assert_eq!(done.run_count, 2);
    assert_eq!(done.last_outcome, Some(CronOutcome::Succeeded));

    let expiring = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "过期任务",
    )
    .await;
    case.clock.advance_ms(30 * DAY_MS + 1);
    let expired = case.scheduler.tick().await.expect("过期 tick");
    assert_eq!(expired.expired, 1);
    assert_eq!(expired.claimed, 0);
    let expired_schedule = schedule_of(&case, &expiring.id).await;
    assert_eq!(expired_schedule.status, oc_core::harness::CronStatus::Done);
    assert_eq!(expired_schedule.next_run_at_ms, None);
    assert_eq!(expired_schedule.last_outcome, Some(CronOutcome::Expired));
    assert_eq!(expired_schedule.run_count, 0);
    assert!(runs_of(&case, &expiring.id).await.is_empty());
}

#[tokio::test]
async fn catch_up_runs_one_missed_slot_while_disabled_catch_up_skips_it() {
    let catch_up = case_with_responses(
        "oc-cron-catch-up",
        settings_with(CronSettings {
            catch_up: true,
            ..CronSettings::default()
        }),
        vec![final_response("补跑完成")],
    )
    .await;
    let schedule = create_schedule(
        &catch_up.scheduler,
        &catch_up.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    catch_up.clock.advance_ms(10 * MINUTE_MS);
    let report = catch_up.scheduler.tick().await.expect("补跑");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.succeeded, 1);
    let runs = runs_of(&catch_up, &schedule.id).await;
    assert_eq!(runs.len(), 1, "只补一次，不补 backlog");
    assert!(runs[0].late);
    assert_eq!(runs[0].scheduled_for_ms, NOW_MS + MINUTE_MS);
    let updated = schedule_of(&catch_up, &schedule.id).await;
    assert_eq!(updated.next_run_at_ms, Some(NOW_MS + 11 * MINUTE_MS));

    let skip = case_with_responses(
        "oc-cron-skip-late",
        settings_with(CronSettings {
            catch_up: false,
            ..CronSettings::default()
        }),
        vec![final_response("下一槽位正常执行")],
    )
    .await;
    let skipped_schedule = create_schedule(
        &skip.scheduler,
        &skip.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    skip.clock.advance_ms(10 * MINUTE_MS);
    let skipped = skip.scheduler.tick().await.expect("跳过迟到槽位");
    assert_eq!(skipped.claimed, 1);
    assert_eq!(skipped.skipped_missed, 1);
    assert_eq!(skipped.succeeded, 0);
    assert!(messages_of(&skip).await.is_empty());
    let runs = runs_of(&skip, &skipped_schedule.id).await;
    assert_eq!(runs[0].status, CronRunStatus::SkippedMissed);
    assert!(runs[0].late);
    assert_eq!(runs[0].turn_id, None);
    let after_skip = schedule_of(&skip, &skipped_schedule.id).await;
    assert_eq!(after_skip.next_run_at_ms, Some(NOW_MS + 11 * MINUTE_MS));
    assert_eq!(after_skip.last_outcome, Some(CronOutcome::SkippedMissed));
    assert_eq!(after_skip.run_count, 0);

    skip.clock.advance_ms(MINUTE_MS);
    let next = skip.scheduler.tick().await.expect("下一槽位");
    assert_eq!(next.succeeded, 1);
    assert_eq!(schedule_of(&skip, &skipped_schedule.id).await.run_count, 1);
}

#[tokio::test]
async fn quota_rejects_creation_and_concurrency_batches_due_schedules() {
    let quota = case_with_responses(
        "oc-cron-quota",
        settings_with(CronSettings {
            max_schedules: 1,
            ..CronSettings::default()
        }),
        vec![final_response("配额内任务")],
    )
    .await;
    create_schedule(
        &quota.scheduler,
        &quota.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    let error = quota
        .scheduler
        .create(CronCreateRequest {
            session_id: quota.session_id.clone(),
            cron: CRON_EVERY_MINUTE.to_owned(),
            prompt: "第二条".to_owned(),
            recurring: true,
            timezone: Some("UTC".to_owned()),
            name: Some("第二条".to_owned()),
        })
        .await
        .expect_err("超出配额必须拒绝");
    assert_eq!(error, CronError::TooManySchedules(1));

    let case = case_with_responses(
        "oc-cron-concurrency",
        settings_with(CronSettings {
            max_concurrent: 2,
            max_schedules: 10,
            ..CronSettings::default()
        }),
        vec![
            final_response("一"),
            final_response("二"),
            final_response("三"),
        ],
    )
    .await;
    let second_session = extra_session(&case.repositories).await;
    let third_session = extra_session(&case.repositories).await;
    let first = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    let second = create_schedule(
        &case.scheduler,
        &second_session,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    let third = create_schedule(
        &case.scheduler,
        &third_session,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    case.clock.advance_ms(MINUTE_MS);

    let first_batch = case.scheduler.tick().await.expect("第一批 tick");
    assert_eq!(first_batch.claimed, 2);
    assert_eq!(first_batch.succeeded, 2);
    assert!(first_batch.has_more_due, "第三个到期任务应留待下一轮");
    let second_batch = case.scheduler.tick().await.expect("第二批 tick");
    assert_eq!(second_batch.claimed, 1);
    assert_eq!(second_batch.succeeded, 1);
    assert!(!second_batch.has_more_due);
    for schedule in [first, second, third] {
        let updated = schedule_of(&case, &schedule.id).await;
        assert_eq!(updated.run_count, 1);
        assert_eq!(updated.last_outcome, Some(CronOutcome::Succeeded));
    }
}

#[tokio::test]
async fn failed_turn_is_recorded_without_immediate_retry() {
    let mock = MockProvider::new(Vec::new());
    mock.push_error(ProviderError::Protocol("模拟模型失败".to_owned()));
    let provider: Arc<dyn ChatProvider> = Arc::new(mock);
    let case = case_with_provider(
        "oc-cron-failure",
        settings_with(CronSettings::default()),
        provider,
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        PROMPT,
    )
    .await;
    case.clock.advance_ms(MINUTE_MS);

    let report = case.scheduler.tick().await.expect("失败 tick");
    assert_eq!(report.claimed, 1);
    assert_eq!(report.failed, 1);
    let runs = runs_of(&case, &schedule.id).await;
    assert_eq!(runs[0].status, CronRunStatus::Failed);
    assert!(
        runs[0]
            .error
            .as_deref()
            .is_some_and(|error| error.contains("模拟模型失败"))
    );
    let updated = schedule_of(&case, &schedule.id).await;
    assert_eq!(updated.next_run_at_ms, Some(NOW_MS + 2 * MINUTE_MS));
    assert_eq!(updated.last_outcome, Some(CronOutcome::Failed));
    assert!(updated.last_error.is_some());
    assert_eq!(updated.run_count, 1);

    let again = case.scheduler.tick().await.expect("不立即重试");
    assert_eq!(again.claimed, 0);
    assert_eq!(runs_of(&case, &schedule.id).await.len(), 1);
}

async fn schedule_of(case: &CronCase, id: &str) -> oc_core::harness::CronSchedule {
    case.repositories
        .cron
        .get_schedule(id)
        .await
        .expect("读取调度")
        .expect("调度存在")
}

async fn runs_of(case: &CronCase, schedule_id: &str) -> Vec<oc_core::harness::CronRun> {
    case.repositories
        .cron
        .list_runs(schedule_id, 20)
        .await
        .expect("读取运行历史")
}

async fn messages_of(case: &CronCase) -> Vec<oc_protocol::MessageNode> {
    case.repositories
        .messages
        .list_messages(&case.session_id)
        .await
        .expect("读取消息")
}
