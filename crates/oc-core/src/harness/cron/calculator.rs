//! Cron 表达式与 IANA 时区计算适配：复用 `croner` + `jiff`，不自行实现解析器。

use croner::Cron;
use croner::parser::{CronParser, Seconds, Year};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::error::CronError;
use super::types::{DEFAULT_CRON_TIMEZONE, MAX_CRON_EXPRESSION_CHARS};

const CRON_FIELD_COUNT: usize = 5;

/// 解析并校验标准 5 字段 POSIX/Vixie cron 表达式。
pub(crate) fn parse_expression(expression: &str) -> Result<Cron, CronError> {
    let trimmed = expression.trim();
    if trimmed.is_empty() {
        return Err(CronError::InvalidCron("表达式不能为空".to_owned()));
    }
    if trimmed.chars().count() > MAX_CRON_EXPRESSION_CHARS {
        return Err(CronError::InvalidCron(format!(
            "表达式不能超过 {MAX_CRON_EXPRESSION_CHARS} 个字符"
        )));
    }
    if trimmed.split_whitespace().count() != CRON_FIELD_COUNT {
        return Err(CronError::InvalidCron(
            "必须为标准 5 字段（分 时 日 月 周）".to_owned(),
        ));
    }
    CronParser::builder()
        .seconds(Seconds::Disallowed)
        .year(Year::Disallowed)
        .build()
        .parse(trimmed)
        .map_err(|error| CronError::InvalidCron(error.to_string()))
}

/// 解析请求时区：显式 IANA 名称优先，否则系统本地时区，无法判定时回退 UTC。
pub(crate) fn resolve_timezone(requested: Option<&str>) -> Result<(String, TimeZone), CronError> {
    if let Some(raw) = requested {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err(CronError::InvalidTimezone("时区不能为空".to_owned()));
        }
        let timezone = TimeZone::get(trimmed).map_err(|error| {
            CronError::InvalidTimezone(format!("未知 IANA 时区 {trimmed}：{error}"))
        })?;
        let canonical = timezone.iana_name().unwrap_or(trimmed).to_owned();
        return Ok((canonical, timezone));
    }
    if let Ok(timezone) = TimeZone::try_system()
        && let Some(name) = timezone.iana_name()
    {
        return Ok((name.to_owned(), timezone));
    }
    TimeZone::get(DEFAULT_CRON_TIMEZONE)
        .map(|timezone| (DEFAULT_CRON_TIMEZONE.to_owned(), timezone))
        .map_err(|error| CronError::Internal(format!("无法加载 UTC 时区：{error}")))
}

/// 计算严格晚于 `after_ms` 的下一次触发时间；搜索范围耗尽返回 `None`。
pub(crate) fn next_occurrence_ms(
    expression: &str,
    timezone_name: &str,
    after_ms: u64,
) -> Result<Option<u64>, CronError> {
    let cron = parse_expression(expression)?;
    let (_, timezone) = resolve_timezone(Some(timezone_name))?;
    let after = timestamp_from_ms(after_ms)?;
    let zoned = after.to_zoned_datetime(timezone);
    match cron.find_next_occurrence(&zoned, false) {
        Ok(next) => {
            let millis = next.timestamp().as_millisecond();
            Ok(Some(u64::try_from(millis).map_err(|_| {
                CronError::Internal("下一次触发时间超出 u64 范围".to_owned())
            })?))
        }
        Err(croner::errors::CronError::TimeSearchLimitExceeded) => Ok(None),
        Err(error) => Err(CronError::InvalidCron(error.to_string())),
    }
}

/// 返回 croner 生成的人类可读英文描述。
pub(crate) fn describe_expression(expression: &str) -> Result<String, CronError> {
    Ok(parse_expression(expression)?.describe())
}

/// 将 UTC 毫秒格式化为指定时区的本地时间；时区或时间无效时回退 UTC/原始毫秒。
pub(crate) fn format_local_ms(ms: u64, timezone_name: &str) -> String {
    let timezone = resolve_timezone(Some(timezone_name))
        .map(|(_, timezone)| timezone)
        .unwrap_or(TimeZone::UTC);
    let Ok(timestamp) = timestamp_from_ms(ms) else {
        return ms.to_string();
    };
    timestamp.to_zoned_datetime(timezone).to_string()
}

fn timestamp_from_ms(ms: u64) -> Result<Timestamp, CronError> {
    let millis = i64::try_from(ms)
        .map_err(|_| CronError::Internal("时间戳超出 i64 可表示范围".to_owned()))?;
    Timestamp::from_millisecond(millis)
        .map_err(|error| CronError::Internal(format!("时间戳无效：{error}")))
}
