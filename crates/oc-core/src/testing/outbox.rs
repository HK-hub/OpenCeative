//! Outbox 白盒测试：退避公式、设置校验、错误摘要截断与报告汇总。

use crate::harness::outbox::{
    MAX_HANDLER_ERROR_CHARS, OutboxDispatchReport, OutboxHandlerError, OutboxSettings,
    retry_delay_ms,
};

#[test]
fn retry_delay_uses_exponential_backoff_and_cap() {
    let settings = OutboxSettings {
        retry_base_delay_ms: 100,
        retry_max_delay_ms: 350,
        ..OutboxSettings::default()
    };
    assert_eq!(retry_delay_ms(&settings, 0), 100);
    assert_eq!(retry_delay_ms(&settings, 1), 100);
    assert_eq!(retry_delay_ms(&settings, 2), 200);
    assert_eq!(retry_delay_ms(&settings, 3), 350);
    assert_eq!(retry_delay_ms(&settings, 64), 350);
}

#[test]
fn settings_validate_ranges_and_base_delay_order() {
    assert!(OutboxSettings::default().validate().is_ok());
    let invalid_cases = [
        OutboxSettings {
            poll_interval_ms: 99,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            poll_interval_ms: 60_001,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            batch_size: 0,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            batch_size: 501,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            max_attempts: 0,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            max_attempts: 21,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            retry_base_delay_ms: 49,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            retry_max_delay_ms: 999,
            ..OutboxSettings::default()
        },
        OutboxSettings {
            retry_base_delay_ms: 2_000,
            retry_max_delay_ms: 1_000,
            ..OutboxSettings::default()
        },
    ];
    for settings in invalid_cases {
        assert!(settings.validate().is_err(), "应拒绝：{settings:?}");
    }
}

#[test]
fn handler_error_truncates_and_cleans_control_chars() {
    let raw = format!("错误\n{}", "x".repeat(MAX_HANDLER_ERROR_CHARS + 50));
    let error = OutboxHandlerError::new(raw);
    assert_eq!(error.message().chars().count(), MAX_HANDLER_ERROR_CHARS);
    assert!(!error.message().contains('\n'));
    assert!(error.message().starts_with("错误 x"));
    assert_eq!(
        OutboxHandlerError::new(" \n ").message(),
        "Outbox 处理器未提供错误信息"
    );
}

#[test]
fn dispatch_report_totals_all_outcomes() {
    let report = OutboxDispatchReport {
        dispatched: 2,
        retried: 1,
        dead_lettered: 3,
        ignored: 4,
    };
    assert_eq!(report.processed(), 10);
}
