//! Cron 调度器共享辅助：提示词/名称校验与过期时间计算。

use crate::harness::cron::{
    CronError, DEFAULT_CRON_NAME, DEFAULT_CRON_NAME_CHARS, MAX_CRON_NAME_CHARS,
    MAX_CRON_PROMPT_CHARS,
};

const MS_PER_DAY: u64 = 86_400_000;

pub(super) fn validate_prompt(prompt: &str) -> Result<(), CronError> {
    if prompt.trim().is_empty() {
        return Err(CronError::InvalidPrompt("提示词不能为空".to_owned()));
    }
    if prompt.chars().count() > MAX_CRON_PROMPT_CHARS {
        return Err(CronError::InvalidPrompt(format!(
            "提示词不能超过 {MAX_CRON_PROMPT_CHARS} 个字符"
        )));
    }
    if prompt.contains('\0') {
        return Err(CronError::InvalidPrompt(
            "提示词不能包含 NUL 字符".to_owned(),
        ));
    }
    Ok(())
}

pub(super) fn resolve_name(requested: Option<&str>, prompt: &str) -> Result<String, CronError> {
    if let Some(raw) = requested {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CronError::InvalidName("名称不能为空".to_owned()));
        }
        if trimmed.chars().count() > MAX_CRON_NAME_CHARS {
            return Err(CronError::InvalidName(format!(
                "名称不能超过 {MAX_CRON_NAME_CHARS} 个字符"
            )));
        }
        return Ok(trimmed.to_owned());
    }
    let derived: String = prompt
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.chars().take(DEFAULT_CRON_NAME_CHARS).collect())
        .unwrap_or_default();
    if derived.is_empty() {
        Ok(DEFAULT_CRON_NAME.to_owned())
    } else {
        Ok(derived)
    }
}

pub(super) fn expiry_for(recurring: bool, max_age_days: u32, now_ms: u64) -> Option<u64> {
    if !recurring || max_age_days == 0 {
        return None;
    }
    let duration = u64::from(max_age_days).saturating_mul(MS_PER_DAY);
    Some(now_ms.saturating_add(duration))
}

pub(super) fn to_usize(value: u64) -> usize {
    usize::try_from(value).unwrap_or(usize::MAX)
}
