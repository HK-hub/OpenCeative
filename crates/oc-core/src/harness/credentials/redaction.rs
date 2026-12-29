//! 秘密值封装与脱敏工具。

/// 脱敏替换文本。
pub const REDACTED_PLACEHOLDER: &str = "***";

/// 脱敏字符串；复用 `secrecy` 的 `Debug` 脱敏与 `zeroize` 内存清理能力。
///
/// 读取明文必须显式调用 [`ExposeSecret::expose_secret`]。
pub use secrecy::{ExposeSecret, SecretString};

/// 将文本中出现的已知秘密替换为脱敏占位符。
pub fn redact_secret(text: &str, secret: &SecretString) -> String {
    let value = secret.expose_secret();
    if value.is_empty() {
        return text.to_owned();
    }
    text.replace(value, REDACTED_PLACEHOLDER)
}
