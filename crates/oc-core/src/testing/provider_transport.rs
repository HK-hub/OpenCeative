//! Provider HTTP 传输辅助测试：Retry-After 秒/HTTP-date 与毫秒头解析。

use std::collections::BTreeMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::harness::provider::ProviderError;
use crate::harness::provider::transport::{
    classify_http_status, is_context_overflow, parse_retry_after_ms, retry_after_ms_from_headers,
};

fn now() -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(1_000_000)
}

fn headers(retry_after: &str) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    headers.insert("retry-after".to_owned(), retry_after.to_owned());
    headers
}

#[test]
fn retry_after_parses_seconds_and_http_date_with_ceiling() {
    assert_eq!(parse_retry_after_ms("3", now()), Some(3_000));
    let date = httpdate::fmt_http_date(now() + Duration::from_secs(4));
    assert_eq!(parse_retry_after_ms(&date, now()), Some(4_000));
    let past = httpdate::fmt_http_date(now() - Duration::from_secs(1));
    assert_eq!(parse_retry_after_ms(&past, now()), None);
    assert_eq!(parse_retry_after_ms("not-a-date", now()), None);
}

#[test]
fn retry_after_headers_prefer_millisecond_header_then_retry_after() {
    let mut both = headers("5");
    both.insert("x-ms-retry-after-ms".to_owned(), "2500".to_owned());
    assert_eq!(retry_after_ms_from_headers(&both, now()), Some(2_500));

    let invalid_ms = headers("5");
    let mut invalid_ms_headers = invalid_ms;
    invalid_ms_headers.insert("x-ms-retry-after-ms".to_owned(), "bad".to_owned());
    assert_eq!(
        retry_after_ms_from_headers(&invalid_ms_headers, now()),
        Some(5_000)
    );

    let date = httpdate::fmt_http_date(now() + Duration::from_secs(4));
    let only_date = headers(&date);
    assert_eq!(retry_after_ms_from_headers(&only_date, now()), Some(4_000));
}

#[test]
fn context_overflow_classifier_covers_major_vendor_phrases() {
    for phrase in [
        "prompt is too long: 210000 tokens > 200000 maximum",
        "This model's maximum context length is 128000 tokens",
        "Your input exceeds the context window of this model",
        "input token count exceeds the maximum allowed",
        "Please reduce the length of the messages",
    ] {
        assert!(is_context_overflow(phrase), "应识别溢出短语：{phrase}");
    }
    assert!(!is_context_overflow("invalid max_tokens value"));
    assert!(!is_context_overflow("unknown model identifier"));
}

#[test]
fn context_overflow_status_mapping_is_limited_to_client_payload_errors() {
    assert!(matches!(
        classify_http_status(400, None, "prompt is too long".to_owned()),
        ProviderError::ContextOverflow(_)
    ));
    assert!(matches!(
        classify_http_status(422, None, "maximum context length exceeded".to_owned()),
        ProviderError::ContextOverflow(_)
    ));
    assert!(matches!(
        classify_http_status(413, None, "payload too large".to_owned()),
        ProviderError::HttpStatus { status: 413, .. }
    ));
    assert!(matches!(
        classify_http_status(400, None, "invalid temperature".to_owned()),
        ProviderError::InvalidRequest(_)
    ));
}

#[test]
fn usage_limit_bodies_are_distinct_from_transient_rate_limits() {
    for message in [
        "You have reached your usage limit for this billing period",
        "insufficient_quota: quota exceeded",
        "Your credit balance is too low",
    ] {
        assert!(matches!(
            classify_http_status(429, Some(1_000), message.to_owned()),
            ProviderError::UsageLimited(_)
        ));
    }
    assert!(matches!(
        classify_http_status(429, Some(1_000), "too many requests".to_owned()),
        ProviderError::RateLimited { .. }
    ));
    assert!(matches!(
        classify_http_status(402, None, "payment required".to_owned()),
        ProviderError::UsageLimited(_)
    ));
}
