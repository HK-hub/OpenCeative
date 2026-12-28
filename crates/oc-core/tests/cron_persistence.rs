//! Cron 仓储契约测试：创建配额、会话隔离、CAS 认领、完成回写、过期与恢复。

mod common;

use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::domain::error::StoreError;
use oc_core::harness::cron::{
    CronDraft, CronOutcome, CronRunFinish, CronRunStart, CronRunStatus, CronScheduleTransition,
    CronStatus,
};

const T0: u64 = 1_000;
const T1: u64 = 2_000;
const T2: u64 = 3_000;
const T_EXPIRE: u64 = 5_000;
const T_NOW: u64 = 6_000;

fn draft(session_id: &str, project_id: &str, next_run_at: u64) -> CronDraft {
    CronDraft {
        session_id: session_id.to_owned(),
        project_id: project_id.to_owned(),
        name: "日报".to_owned(),
        cron_expression: "* * * * *".to_owned(),
        timezone: "UTC".to_owned(),
        prompt: "汇总变更".to_owned(),
        recurring: true,
        next_run_at_ms: Some(next_run_at),
        expires_at_ms: Some(T_EXPIRE),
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

#[tokio::test]
async fn schedule_creation_enforces_quota_and_session_scope() {
    let root = temp_root("oc-cron-persist-scope");
    let (repositories, session_id) = setup_session(&root).await;
    let project_id = project_id_of(&repositories, &session_id).await;

    let first = repositories
        .cron
        .create_schedule(draft(&session_id, &project_id, T1), 1)
        .await
        .expect("创建调度")
        .expect("配额内可创建");
    assert_eq!(first.status, CronStatus::Active);
    assert_eq!(first.next_run_at_ms, Some(T1));
    assert_eq!(first.expires_at_ms, Some(T_EXPIRE));
    assert_eq!(first.run_count, 0);
    assert_eq!(
        repositories
            .cron
            .count_active_schedules()
            .await
            .expect("统计"),
        1
    );

    let blocked = repositories
        .cron
        .create_schedule(draft(&session_id, &project_id, T2), 1)
        .await
        .expect("配额检查");
    assert!(blocked.is_none(), "达到上限时必须在事务内拒绝");
    let second = repositories
        .cron
        .create_schedule(draft(&session_id, &project_id, T2), 2)
        .await
        .expect("放宽上限")
        .expect("可创建");
    assert_ne!(first.id, second.id);

    let listed = repositories
        .cron
        .list_schedules(&session_id)
        .await
        .expect("列举");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, first.id, "按创建顺序返回");
    assert_eq!(
        repositories
            .cron
            .list_schedules("other-session")
            .await
            .expect("隔离查询")
            .len(),
        0
    );

    let missing = repositories
        .cron
        .create_schedule(draft("missing-session", &project_id, T1), 10)
        .await
        .expect_err("会话不存在必须失败");
    assert!(matches!(missing, StoreError::SessionNotFound(_)));

    assert!(
        !repositories
            .cron
            .delete_schedule("other-session", &first.id)
            .await
            .expect("跨会话删除")
    );
    assert!(
        repositories
            .cron
            .get_schedule(&first.id)
            .await
            .expect("读取")
            .is_some()
    );
    assert!(
        repositories
            .cron
            .delete_schedule(&session_id, &first.id)
            .await
            .expect("删除")
    );
    assert!(
        repositories
            .cron
            .get_schedule(&first.id)
            .await
            .expect("读取")
            .is_none()
    );
    assert!(
        !repositories
            .cron
            .delete_schedule(&session_id, &first.id)
            .await
            .expect("重复删除")
    );
}

#[tokio::test]
async fn claim_cas_finish_expire_and_recovery_update_stats_atomically() {
    let root = temp_root("oc-cron-persist-tx");
    let (repositories, session_id) = setup_session(&root).await;
    let project_id = project_id_of(&repositories, &session_id).await;
    let schedule = repositories
        .cron
        .create_schedule(draft(&session_id, &project_id, T1), 10)
        .await
        .expect("创建")
        .expect("配额内");

    assert!(
        repositories
            .cron
            .list_due_schedules(T0, 10)
            .await
            .expect("未到期")
            .is_empty()
    );
    assert_eq!(
        repositories
            .cron
            .next_scheduled_at_ms()
            .await
            .expect("最近触发"),
        Some(T1)
    );

    let first_transition = transition(&schedule.id, T1, Some(T2), CronStatus::Active, T1);
    let start = run_start("run-1", &schedule.id, T1, false);
    assert!(
        repositories
            .cron
            .claim_due(first_transition.clone(), start)
            .await
            .expect("首次认领")
    );
    assert!(
        !repositories
            .cron
            .claim_due(
                first_transition,
                run_start("run-dup", &schedule.id, T1, false),
            )
            .await
            .expect("重复认领"),
        "同一槽位 CAS 只能成功一次"
    );
    let claimed = repositories
        .cron
        .get_schedule(&schedule.id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(claimed.next_run_at_ms, Some(T2));
    let runs = repositories
        .cron
        .list_runs(&schedule.id, 10)
        .await
        .expect("列举运行");
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, CronRunStatus::Running);
    assert_eq!(runs[0].finished_at_ms, None);

    repositories
        .cron
        .finish_run(CronRunFinish {
            run_id: "run-1".to_owned(),
            schedule_id: schedule.id.clone(),
            status: CronRunStatus::Succeeded,
            finished_at_ms: 1_500,
            turn_id: Some("turn-1".to_owned()),
            agent_run_id: Some("agent-run-1".to_owned()),
            error: None,
            outcome: CronOutcome::Succeeded,
        })
        .await
        .expect("完成运行");
    let finished = repositories
        .cron
        .get_schedule(&schedule.id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(finished.run_count, 1);
    assert_eq!(finished.last_run_at_ms, Some(1_500));
    assert_eq!(finished.last_outcome, Some(CronOutcome::Succeeded));
    assert_eq!(finished.updated_at_ms, 1_500);
    let runs = repositories
        .cron
        .list_runs(&schedule.id, 10)
        .await
        .expect("列举运行");
    assert_eq!(runs[0].status, CronRunStatus::Succeeded);
    assert_eq!(runs[0].turn_id.as_deref(), Some("turn-1"));
    assert_eq!(runs[0].run_id.as_deref(), Some("agent-run-1"));

    assert!(
        repositories
            .cron
            .claim_due(
                transition(&schedule.id, T2, Some(3_500), CronStatus::Active, T2),
                run_start("run-2", &schedule.id, T2, false),
            )
            .await
            .expect("再次认领")
    );
    repositories
        .cron
        .finish_run(CronRunFinish {
            run_id: "run-2".to_owned(),
            schedule_id: schedule.id.clone(),
            status: CronRunStatus::SkippedBusy,
            finished_at_ms: 2_200,
            turn_id: None,
            agent_run_id: None,
            error: None,
            outcome: CronOutcome::SkippedBusy,
        })
        .await
        .expect("忙碌跳过");
    let skipped = repositories
        .cron
        .get_schedule(&schedule.id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(skipped.run_count, 1, "跳过不增加实际执行次数");
    assert_eq!(skipped.last_run_at_ms, Some(1_500));
    assert_eq!(skipped.last_outcome, Some(CronOutcome::SkippedBusy));

    assert!(
        repositories
            .cron
            .claim_due(
                transition(&schedule.id, 3_500, Some(4_500), CronStatus::Active, 3_500),
                run_start("run-3", &schedule.id, 3_500, false),
            )
            .await
            .expect("第三次认领")
    );
    assert_eq!(
        repositories
            .cron
            .mark_interrupted_runs(4_000)
            .await
            .expect("中断恢复"),
        1
    );
    let interrupted = repositories
        .cron
        .list_runs(&schedule.id, 10)
        .await
        .expect("列举运行")
        .into_iter()
        .find(|run| run.id == "run-3")
        .expect("存在 run-3");
    assert_eq!(interrupted.status, CronRunStatus::Interrupted);
    assert_eq!(interrupted.finished_at_ms, Some(4_000));

    assert_eq!(
        repositories
            .cron
            .expire_schedules(T_NOW)
            .await
            .expect("过期处理"),
        1
    );
    let expired = repositories
        .cron
        .get_schedule(&schedule.id)
        .await
        .expect("读取")
        .expect("存在");
    assert_eq!(expired.status, CronStatus::Done);
    assert_eq!(expired.next_run_at_ms, None);
    assert_eq!(expired.last_outcome, Some(CronOutcome::Expired));
    assert!(
        repositories
            .cron
            .list_due_schedules(T_NOW, 10)
            .await
            .expect("过期后不再到期")
            .is_empty()
    );
    assert_eq!(
        repositories
            .cron
            .count_active_schedules()
            .await
            .expect("统计"),
        0
    );

    assert!(
        repositories
            .cron
            .delete_schedule(&session_id, &schedule.id)
            .await
            .expect("删除级联")
    );
    assert!(
        repositories
            .cron
            .list_runs(&schedule.id, 10)
            .await
            .expect("级联删除")
            .is_empty()
    );
}

fn transition(
    schedule_id: &str,
    expected_next_run_at_ms: u64,
    next_run_at_ms: Option<u64>,
    next_status: CronStatus,
    now_ms: u64,
) -> CronScheduleTransition {
    CronScheduleTransition {
        schedule_id: schedule_id.to_owned(),
        expected_next_run_at_ms,
        next_run_at_ms,
        next_status,
        now_ms,
    }
}

fn run_start(id: &str, schedule_id: &str, scheduled_for_ms: u64, late: bool) -> CronRunStart {
    CronRunStart {
        id: id.to_owned(),
        schedule_id: schedule_id.to_owned(),
        scheduled_for_ms,
        started_at_ms: scheduled_for_ms,
        late,
    }
}
