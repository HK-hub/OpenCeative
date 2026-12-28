//! 记忆内容哈希：用于同作用域内的去重。

use ring::digest::{Context as DigestContext, SHA256};

/// 计算记忆内容摘要（十六进制，截断为 32 字符）。
pub(super) fn content_hash(scope: &str, scope_id: &str, content: &str) -> String {
    let mut hasher = DigestContext::new(&SHA256);
    hasher.update(scope.as_bytes());
    hasher.update(b"\x1f");
    hasher.update(scope_id.as_bytes());
    hasher.update(b"\x1f");
    hasher.update(content.trim().to_lowercase().as_bytes());
    let digest = hasher.finish();
    let mut encoded = String::with_capacity(32);
    for byte in digest.as_ref().iter().take(16) {
        encoded.push_str(&format!("{byte:02x}"));
    }
    encoded
}
