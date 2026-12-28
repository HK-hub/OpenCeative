//! 记忆写入脱敏与写入门禁。
//!
//! 记忆会长期留在本地库并反复进入模型上下文，因此写入前必须剥离
//! 形似凭据的片段；规则与 MiniMax Code `secret-redactor` 的做法一致。

use std::sync::LazyLock;

use regex::Regex;

use super::entry::MemoryDraft;
use super::error::MemoryError;
use super::ports::MemoryWritePolicy;

/// 命中敏感规则后写入的占位标记。
pub const REDACTION_MARK: &str = "[REDACTED]";

/// 重要性允许的最小值。
pub const MIN_IMPORTANCE: u8 = 1;
/// 重要性允许的最大值。
pub const MAX_IMPORTANCE: u8 = 5;

static SECRET_PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    [
        r"\b(?:sk|ak)-[A-Za-z0-9_-]{16,}\b",
        r"\bBearer\s+[A-Za-z0-9._~+/=-]{12,}\b",
        r"(?i)\b((?:api[_-]?key|access[_-]?token|password)\s*[:=]\s*)[^\s,;]+",
    ]
    .iter()
    .filter_map(|pattern| Regex::new(pattern).ok())
    .collect()
});

/// 把文本中的疑似凭据替换为占位标记。
pub fn redact_secrets(content: &str) -> String {
    let mut redacted = content.to_owned();
    for pattern in SECRET_PATTERNS.iter() {
        redacted = pattern
            .replace_all(&redacted, |captures: &regex::Captures<'_>| {
                let prefix = captures.get(1).map_or("", |group| group.as_str());
                format!("{prefix}{REDACTION_MARK}")
            })
            .into_owned();
    }
    redacted
}

/// 默认写入策略：校验长度与重要性、规范空白并执行脱敏。
pub struct SecretMemoryPolicy {
    max_content_chars: usize,
}

impl SecretMemoryPolicy {
    /// 以单条记忆字符上限创建策略。
    pub fn new(max_content_chars: usize) -> Self {
        Self { max_content_chars }
    }
}

impl MemoryWritePolicy for SecretMemoryPolicy {
    fn prepare(&self, draft: MemoryDraft) -> Result<MemoryDraft, MemoryError> {
        if !(MIN_IMPORTANCE..=MAX_IMPORTANCE).contains(&draft.importance) {
            return Err(MemoryError::InvalidImportance(draft.importance));
        }
        let normalized = draft.content.trim();
        if normalized.is_empty() {
            return Err(MemoryError::EmptyContent);
        }
        let redacted = redact_secrets(normalized);
        let actual = redacted.chars().count();
        if actual > self.max_content_chars {
            return Err(MemoryError::ContentTooLong {
                actual,
                limit: self.max_content_chars,
            });
        }
        Ok(MemoryDraft {
            content: redacted,
            ..draft
        })
    }
}
