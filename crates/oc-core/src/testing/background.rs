//! 后台任务白盒测试：输出环截断与偏移、UTF-8 字符边界、状态与配置校验。

use crate::harness::background::buffer::OutputBuffer;
use crate::harness::background::{
    BackgroundSettings, BackgroundStatus, DEFAULT_BACKGROUND_MAX_CONCURRENT,
    DEFAULT_BACKGROUND_MAX_OUTPUT_BYTES, DEFAULT_BACKGROUND_MAX_WAIT_MS,
    MAX_BACKGROUND_MAX_CONCURRENT, MAX_BACKGROUND_MAX_OUTPUT_BYTES, MAX_BACKGROUND_MAX_WAIT_MS,
    MIN_BACKGROUND_MAX_OUTPUT_BYTES, MIN_BACKGROUND_MAX_WAIT_MS,
};

#[test]
fn status_labels_and_terminal_states_are_stable() {
    assert_eq!(BackgroundStatus::Running.as_str(), "running");
    assert!(!BackgroundStatus::Running.is_terminal());
    assert_eq!(BackgroundStatus::Succeeded.as_str(), "succeeded");
    assert_eq!(BackgroundStatus::Failed.as_str(), "failed");
    assert_eq!(BackgroundStatus::Killed.as_str(), "killed");
    for status in [
        BackgroundStatus::Succeeded,
        BackgroundStatus::Failed,
        BackgroundStatus::Killed,
    ] {
        assert!(status.is_terminal());
    }
}

#[test]
fn output_buffer_reads_incrementally_from_absolute_offset() {
    let mut buffer = OutputBuffer::new(64);
    buffer.push(b"hello ");
    let (content, next, lost) = buffer.read_from(0);
    assert_eq!(content, "hello ");
    assert_eq!(next, 6);
    assert!(!lost);

    buffer.push(b"world");
    let (content, next, lost) = buffer.read_from(next);
    assert_eq!(content, "world");
    assert_eq!(next, 11);
    assert!(!lost);

    let (content, next, _) = buffer.read_from(next);
    assert!(content.is_empty());
    assert_eq!(next, 11);
}

#[test]
fn output_buffer_drops_oldest_bytes_and_reports_lost_prefix() {
    let mut buffer = OutputBuffer::new(4);
    buffer.push(b"abcdef");
    assert_eq!(buffer.total(), 6);
    assert!(buffer.truncated());

    let (content, next, lost) = buffer.read_from(0);
    assert_eq!(content, "cdef", "只保留最近 4 字节");
    assert_eq!(next, 6);
    assert!(lost, "请求的偏移早于缓冲起点应报告前缀丢失");

    let (content, next, lost) = buffer.read_from(4);
    assert_eq!(content, "ef");
    assert_eq!(next, 6);
    assert!(!lost);
}

#[test]
fn output_buffer_defers_incomplete_utf8_sequence_until_complete() {
    let mut buffer = OutputBuffer::new(32);
    let bytes = "中".as_bytes();
    buffer.push(&bytes[..2]);
    let (content, next, _) = buffer.read_from(0);
    assert!(content.is_empty(), "不完整字符不应解码为乱码");
    assert_eq!(next, 0, "偏移不能越过不完整字符");

    buffer.push(&bytes[2..]);
    let (content, next, _) = buffer.read_from(0);
    assert_eq!(content, "中");
    assert_eq!(next, 3);
}

#[test]
fn settings_validate_rejects_out_of_range_values() {
    let valid = BackgroundSettings::default();
    assert!(valid.validate().is_ok());
    assert_eq!(valid.max_output_bytes, DEFAULT_BACKGROUND_MAX_OUTPUT_BYTES);
    assert_eq!(valid.max_concurrent, DEFAULT_BACKGROUND_MAX_CONCURRENT);
    assert_eq!(valid.max_wait_ms, DEFAULT_BACKGROUND_MAX_WAIT_MS);

    let cases = [
        BackgroundSettings {
            max_output_bytes: MIN_BACKGROUND_MAX_OUTPUT_BYTES - 1,
            ..valid
        },
        BackgroundSettings {
            max_output_bytes: MAX_BACKGROUND_MAX_OUTPUT_BYTES + 1,
            ..valid
        },
        BackgroundSettings {
            max_concurrent: 0,
            ..valid
        },
        BackgroundSettings {
            max_concurrent: MAX_BACKGROUND_MAX_CONCURRENT + 1,
            ..valid
        },
        BackgroundSettings {
            max_wait_ms: MIN_BACKGROUND_MAX_WAIT_MS - 1,
            ..valid
        },
        BackgroundSettings {
            max_wait_ms: MAX_BACKGROUND_MAX_WAIT_MS + 1,
            ..valid
        },
    ];
    for settings in cases {
        assert!(
            settings.validate().is_err(),
            "越界配置必须校验失败：{settings:?}"
        );
    }
}
