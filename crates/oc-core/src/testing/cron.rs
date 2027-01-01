//! Cron 调度白盒测试：配置校验、5 字段表达式/时区计算、消息格式化与枚举映射。

use crate::harness::cron::{
    CronOutcome, CronRunStatus, CronSchedule, CronSettings, CronStatus, DEFAULT_CRON_MAX_AGE_DAYS,
    DEFAULT_CRON_MAX_CONCURRENT, DEFAULT_CRON_MAX_SCHEDULES, DEFAULT_CRON_POLL_INTERVAL_MS,
    MAX_CRON_MAX_AGE_DAYS, MAX_CRON_MAX_CONCURRENT, MAX_CRON_MAX_SCHEDULES,
    MAX_CRON_POLL_INTERVAL_MS, MIN_CRON_POLL_INTERVAL_MS, describe_expression, format_local_ms,
    format_scheduled_task_message, next_occurrence_ms, parse_expression, resolve_timezone,
};
use std::sync::Arc;

use oc_protocol::{ApprovalDecision, ApprovalRisk};

use crate::harness::approval::{
    ApprovalGateway, ApprovalPrompt, AutoApprovalGateway, UnattendedApprovalGateway,
};
use crate::harness::cron::UnattendedApproval;

const HOUR_MS: u64 = 3_600_000;
const DAY_MS: u64 = 86_400_000;
/// 2026-01-05T00:00:00Z（周一）。
const MONDAY_MS: u64 = 1_767_571_200_000;
/// 2026-01-03T00:00:00Z（周六）。
const SATURDAY_MS: u64 = 1_767_398_400_000;
/// 2026-01-04T09:00:00Z（周日）。
const SUNDAY_0900Z_MS: u64 = 1_767_517_200_000;

#[test]
fn cron_settings_validate_defaults_and_bounds() {
    let defaults = CronSettings::default();
    assert!(defaults.validate().is_ok());
    assert_eq!(defaults.max_schedules, DEFAULT_CRON_MAX_SCHEDULES);
    assert_eq!(defaults.max_concurrent, DEFAULT_CRON_MAX_CONCURRENT);
    assert_eq!(defaults.max_age_days, DEFAULT_CRON_MAX_AGE_DAYS);
    assert_eq!(defaults.poll_interval_ms, DEFAULT_CRON_POLL_INTERVAL_MS);
    assert!(defaults.enabled && defaults.catch_up);
    assert_eq!(defaults.unattended_approval, UnattendedApproval::Deny);

    for invalid in [
        CronSettings {
            max_schedules: 0,
            ..defaults
        },
        CronSettings {
            max_schedules: MAX_CRON_MAX_SCHEDULES + 1,
            ..defaults
        },
        CronSettings {
            max_concurrent: 0,
            ..defaults
        },
        CronSettings {
            max_concurrent: MAX_CRON_MAX_CONCURRENT + 1,
            ..defaults
        },
        CronSettings {
            max_age_days: MAX_CRON_MAX_AGE_DAYS + 1,
            ..defaults
        },
        CronSettings {
            poll_interval_ms: MIN_CRON_POLL_INTERVAL_MS - 1,
            ..defaults
        },
        CronSettings {
            poll_interval_ms: MAX_CRON_POLL_INTERVAL_MS + 1,
            ..defaults
        },
    ] {
        assert!(invalid.validate().is_err(), "越界配置必须拒绝：{invalid:?}");
    }
    let edge = CronSettings {
        max_schedules: MAX_CRON_MAX_SCHEDULES,
        max_concurrent: MAX_CRON_MAX_CONCURRENT,
        max_age_days: MAX_CRON_MAX_AGE_DAYS,
        poll_interval_ms: MAX_CRON_POLL_INTERVAL_MS,
        ..defaults
    };
    assert!(edge.validate().is_ok());
}

#[tokio::test]
async fn unattended_approval_gateway_applies_deny_allow_and_inherit() {
    let prompt = ApprovalPrompt {
        id: "approval-1".to_owned(),
        session_id: "session-1".to_owned(),
        run_id: "run-1".to_owned(),
        tool_call_id: "call-1".to_owned(),
        tool_name: "write_file".to_owned(),
        risk: ApprovalRisk::Medium,
        summary: "写入文件".to_owned(),
        call_index: 0,
        arguments_digest: "digest".to_owned(),
        controller_epoch: None,
        expires_at_ms: None,
    };
    let allow_inner: Arc<dyn ApprovalGateway> =
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow));
    let deny_inner: Arc<dyn ApprovalGateway> =
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Deny));
    let (_tx, cancel) = tokio::sync::watch::channel(false);
    let denied = UnattendedApprovalGateway::new(Arc::clone(&allow_inner), UnattendedApproval::Deny);
    assert_eq!(
        denied
            .request_approval(prompt.clone(), cancel.clone())
            .await
            .expect("deny 决策"),
        ApprovalDecision::Deny
    );
    let allowed =
        UnattendedApprovalGateway::new(Arc::clone(&deny_inner), UnattendedApproval::Allow);
    assert_eq!(
        allowed
            .request_approval(prompt.clone(), cancel.clone())
            .await
            .expect("allow 决策"),
        ApprovalDecision::Allow
    );
    let inherited =
        UnattendedApprovalGateway::new(Arc::clone(&deny_inner), UnattendedApproval::Inherit);
    assert_eq!(
        inherited
            .request_approval(prompt, cancel)
            .await
            .expect("inherit 转发"),
        ApprovalDecision::Deny
    );
}

#[test]
fn next_occurrence_uses_timezone_and_is_strictly_after() {
    let next = next_occurrence_ms("0 9 * * 1-5", "Asia/Shanghai", MONDAY_MS)
        .expect("表达式合法")
        .expect("存在下一次触发");
    assert_eq!(next, MONDAY_MS + HOUR_MS, "上海 09:00 等于 UTC 01:00");

    let following = next_occurrence_ms("0 9 * * 1-5", "Asia/Shanghai", next)
        .expect("表达式合法")
        .expect("存在下一次触发");
    assert_eq!(following, next + DAY_MS, "严格晚于当前触发时刻");
    let formatted = format_local_ms(following, "Asia/Shanghai");
    assert!(formatted.contains("2026-01-06T09:00:00"));
    assert!(formatted.contains("+08:00"));
}

#[test]
fn sunday_matches_zero_and_seven_with_five_fields() {
    let zero = next_occurrence_ms("0 9 * * 0", "UTC", SATURDAY_MS)
        .expect("0 合法")
        .expect("下一次触发");
    let seven = next_occurrence_ms("0 9 * * 7", "UTC", SATURDAY_MS)
        .expect("7 合法")
        .expect("下一次触发");
    assert_eq!(zero, SUNDAY_0900Z_MS);
    assert_eq!(seven, zero, "POSIX/Vixie 中 0 与 7 都代表周日");
}

#[test]
fn dst_transition_uses_correct_utc_offset() {
    /// 2026-03-08T00:00:00Z（纽约夏令时切换日）。
    const DST_DAY_START_MS: u64 = 1_772_928_000_000;
    /// 2026-03-08 09:00 EDT = 13:00 UTC。
    const DST_NINE_AM_MS: u64 = 1_772_974_800_000;
    let next = next_occurrence_ms("0 9 * * *", "America/New_York", DST_DAY_START_MS)
        .expect("表达式合法")
        .expect("存在下一次触发");
    assert_eq!(next, DST_NINE_AM_MS);
    let formatted = format_local_ms(next, "America/New_York");
    assert!(formatted.contains("2026-03-08T09:00:00"));
    assert!(formatted.contains("-04:00"));
}

#[test]
fn invalid_expressions_and_timezones_are_rejected() {
    for expression in [
        "",
        "0 9 * *",
        "0 0 9 * * *",
        "not a cron at all here",
        "61 9 * * *",
    ] {
        assert!(
            parse_expression(expression).is_err(),
            "非法表达式必须拒绝：{expression}"
        );
    }
    assert!(matches!(
        resolve_timezone(Some("Not/AZone")),
        Err(crate::harness::cron::CronError::InvalidTimezone(_))
    ));
    assert!(matches!(
        resolve_timezone(Some("   ")),
        Err(crate::harness::cron::CronError::InvalidTimezone(_))
    ));
    let (name, _) = resolve_timezone(None).expect("系统时区或 UTC 回退必须成功");
    assert!(!name.is_empty());
    let description = describe_expression("0 9 * * 1-5").expect("描述生成");
    assert!(!description.is_empty());
    assert!(format_local_ms(0, "UTC").contains("1970-01-01T00:00:00"));
}

#[test]
fn scheduled_task_message_declares_harness_injection_and_sanitizes_attrs() {
    let schedule = sample_schedule("cron-1", "日报\"任务\nA", "汇总今天的变更");
    let message = format_scheduled_task_message(&schedule, 1_000, 1_500, true);
    assert!(message.contains("不是用户实时输入"));
    assert!(message.contains(
        "<scheduled-task id=\"cron-1\" name=\"日报'任务 A\" scheduled_for_ms=\"1000\" fired_at_ms=\"1500\" late=\"true\">"
    ));
    assert!(message.contains("汇总今天的变更"));
    assert!(message.ends_with("</scheduled-task>"));
}

#[test]
fn status_and_outcome_round_trip_stable_strings() {
    for status in [CronStatus::Active, CronStatus::Done] {
        assert_eq!(CronStatus::parse(status.as_str()), Some(status));
    }
    for status in [
        CronRunStatus::Running,
        CronRunStatus::Succeeded,
        CronRunStatus::Failed,
        CronRunStatus::SkippedBusy,
        CronRunStatus::SkippedMissed,
        CronRunStatus::Cancelled,
        CronRunStatus::Interrupted,
    ] {
        assert_eq!(CronRunStatus::parse(status.as_str()), Some(status));
    }
    for outcome in [
        CronOutcome::Succeeded,
        CronOutcome::Failed,
        CronOutcome::SkippedBusy,
        CronOutcome::SkippedMissed,
        CronOutcome::Cancelled,
        CronOutcome::Expired,
    ] {
        assert_eq!(CronOutcome::parse(outcome.as_str()), Some(outcome));
    }
    assert_eq!(
        CronRunStatus::SkippedBusy.outcome(),
        Some(CronOutcome::SkippedBusy)
    );
    assert_eq!(CronRunStatus::Running.outcome(), None);
    assert!(CronRunStatus::Succeeded.is_attempted_execution());
    assert!(!CronRunStatus::SkippedMissed.is_attempted_execution());
}

fn sample_schedule(id: &str, name: &str, prompt: &str) -> CronSchedule {
    CronSchedule {
        id: id.to_owned(),
        session_id: "session-1".to_owned(),
        project_id: "project-1".to_owned(),
        name: name.to_owned(),
        cron_expression: "0 9 * * 1-5".to_owned(),
        timezone: "Asia/Shanghai".to_owned(),
        prompt: prompt.to_owned(),
        recurring: true,
        status: CronStatus::Active,
        next_run_at_ms: Some(2_000),
        expires_at_ms: None,
        last_run_at_ms: None,
        last_outcome: None,
        last_error: None,
        run_count: 0,
        created_at_ms: 1_000,
        updated_at_ms: 1_000,
    }
}
