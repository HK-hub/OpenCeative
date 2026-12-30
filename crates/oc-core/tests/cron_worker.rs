//! Cron worker 与启动恢复测试：到期自动执行、关闭信号退出、遗留 running 标记 interrupted。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::cron_support::{
    CRON_EVERY_MINUTE, MINUTE_MS, NOW_MS, case_with_responses, create_schedule, settings_with,
};
use common::harness_support::final_response;
use common::subagent_support::wait_until;
use oc_core::harness::{
    CronRunStart, CronRunStatus, CronScheduleTransition, CronSettings, CronStatus, run_cron_worker,
};
use tokio::sync::watch;

#[tokio::test]
async fn worker_executes_due_schedule_and_exits_on_shutdown() {
    let case = case_with_responses(
        "oc-cron-worker",
        settings_with(CronSettings::default()),
        vec![final_response("worker 完成")],
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "由 worker 执行",
    )
    .await;
    case.clock.advance_ms(MINUTE_MS);
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let worker = tokio::spawn(run_cron_worker(
        Arc::clone(&case.scheduler),
        5,
        shutdown_rx,
        None,
    ));

    let repositories = case.repositories.clone();
    let schedule_id = schedule.id.clone();
    wait_until(2_000, || {
        let repositories = repositories.clone();
        let schedule_id = schedule_id.clone();
        async move {
            repositories
                .cron
                .list_runs(&schedule_id, 10)
                .await
                .map(|runs| {
                    runs.iter()
                        .any(|run| run.status == CronRunStatus::Succeeded)
                })
                .unwrap_or(false)
        }
    })
    .await;

    let _ = shutdown_tx.send(true);
    tokio::time::timeout(Duration::from_secs(2), worker)
        .await
        .expect("worker 应在关闭信号后退出")
        .expect("worker 任务不应 panic");
    let updated = case
        .repositories
        .cron
        .get_schedule(&schedule.id)
        .await
        .expect("读取调度")
        .expect("调度存在");
    assert_eq!(updated.run_count, 1);
    assert_eq!(updated.next_run_at_ms, Some(NOW_MS + 2 * MINUTE_MS));
}

#[tokio::test]
async fn recover_interrupted_marks_orphaned_running_runs() {
    let case = case_with_responses(
        "oc-cron-recover",
        settings_with(CronSettings::default()),
        Vec::new(),
    )
    .await;
    let schedule = create_schedule(
        &case.scheduler,
        &case.session_id,
        CRON_EVERY_MINUTE,
        true,
        "恢复测试",
    )
    .await;
    let expected = schedule.next_run_at_ms.expect("存在下一次触发");
    let claimed = case
        .repositories
        .cron
        .claim_due(
            CronScheduleTransition {
                schedule_id: schedule.id.clone(),
                expected_next_run_at_ms: expected,
                next_run_at_ms: Some(expected + MINUTE_MS),
                next_status: CronStatus::Active,
                now_ms: NOW_MS,
            },
            CronRunStart {
                id: "orphan-run".to_owned(),
                schedule_id: schedule.id.clone(),
                scheduled_for_ms: expected,
                started_at_ms: NOW_MS,
                late: false,
            },
        )
        .await
        .expect("认领");
    assert!(claimed);

    assert_eq!(
        case.scheduler
            .recover_interrupted()
            .await
            .expect("恢复 interrupted"),
        1
    );
    let runs = case
        .repositories
        .cron
        .list_runs(&schedule.id, 10)
        .await
        .expect("读取运行历史");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, CronRunStatus::Interrupted);
    assert_eq!(runs[0].finished_at_ms, Some(NOW_MS));
}
