//! 工具参数 SHA-256 摘要与审批摘要截断。

use ring::digest::{SHA256, digest};

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

/// 计算工具参数的规范化 SHA-256 hex 摘要。
pub(crate) fn arguments_digest(raw: &str) -> String {
    let digest = digest(&SHA256, raw.as_bytes());
    let mut encoded = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        encoded.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
        encoded.push(HEX_DIGITS[usize::from(byte & 0x0f)] as char);
    }
    encoded
}

pub(super) fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(limit).collect();
    truncated.push_str("...");
    truncated
}
