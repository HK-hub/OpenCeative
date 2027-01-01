//! 定时任务工具输出格式化：本地时间展示、单行摘要与列表渲染。

use crate::harness::cron::{CronSchedule, MAX_CRON_PROMPT_PREVIEW_CHARS, calculator};

const EMPTY_LIST: &str = "当前会话没有定时任务";
const LIST_HEADER_PREFIX: &str = "当前会话定时任务（";
const LIST_HEADER_SUFFIX: &str = " 个）：";
const NEVER_EXPIRES: &str = "永不过期";
const NONE_VALUE: &str = "无";
const PROMPT_PREVIEW_PREFIX: &str = " | prompt=";
const ELLIPSIS: &str = "...";

pub(super) fn render_created(schedule: &CronSchedule) -> String {
    let description =
        calculator::describe_expression(&schedule.cron_expression).unwrap_or_default();
    format!(
        "已创建定时任务：id={} status={} recurring={} cron=\"{}\" timezone={} name=\"{}\"\n计划说明：{}\n下次触发：{} ({} ms)\n过期时间：{}",
        schedule.id,
        schedule.status.as_str(),
        schedule.recurring,
        sanitize_display(&schedule.cron_expression),
        schedule.timezone,
        sanitize_display(&schedule.name),
        description,
        format_time(schedule.next_run_at_ms, &schedule.timezone),
        schedule
            .next_run_at_ms
            .map_or_else(|| NONE_VALUE.to_owned(), |value| value.to_string()),
        format_expires(schedule),
    )
}

pub(super) fn render_list(schedules: &[CronSchedule]) -> String {
    if schedules.is_empty() {
        return EMPTY_LIST.to_owned();
    }
    let mut rendered = format!(
        "{LIST_HEADER_PREFIX}{}{LIST_HEADER_SUFFIX}",
        schedules.len()
    );
    for schedule in schedules {
        rendered.push('\n');
        rendered.push_str(&render_line(schedule));
    }
    rendered
}

pub(super) fn render_paused(schedule: &CronSchedule) -> String {
    format!(
        "已暂停定时任务：id={} status={} name=\"{}\"",
        schedule.id,
        schedule.status.as_str(),
        sanitize_display(&schedule.name),
    )
}

pub(super) fn render_resumed(schedule: &CronSchedule) -> String {
    format!(
        "已恢复定时任务：id={} status={} name=\"{}\"\n下次触发：{}",
        schedule.id,
        schedule.status.as_str(),
        sanitize_display(&schedule.name),
        format_time(schedule.next_run_at_ms, &schedule.timezone),
    )
}

pub(super) fn render_updated(schedule: &CronSchedule) -> String {
    format!(
        "已更新定时任务：id={} status={} recurring={} cron=\"{}\" timezone={} name=\"{}\"\n下次触发：{}",
        schedule.id,
        schedule.status.as_str(),
        schedule.recurring,
        sanitize_display(&schedule.cron_expression),
        schedule.timezone,
        sanitize_display(&schedule.name),
        format_time(schedule.next_run_at_ms, &schedule.timezone),
    )
}

fn render_line(schedule: &CronSchedule) -> String {
    let outcome = schedule
        .last_outcome
        .map_or(NONE_VALUE, |outcome| outcome.as_str());
    let mut line = format!(
        "- id={} | status={} | recurring={} | cron=\"{}\" | timezone={} | next={} | expires={} | last_run={} | last_outcome={} | run_count={} | name=\"{}\"{}{}",
        schedule.id,
        schedule.status.as_str(),
        schedule.recurring,
        sanitize_display(&schedule.cron_expression),
        schedule.timezone,
        format_time(schedule.next_run_at_ms, &schedule.timezone),
        format_expires(schedule),
        format_time(schedule.last_run_at_ms, &schedule.timezone),
        outcome,
        schedule.run_count,
        sanitize_display(&schedule.name),
        PROMPT_PREVIEW_PREFIX,
        summarize_prompt(&schedule.prompt),
    );
    if let Some(error) = &schedule.last_error {
        line.push_str(" | last_error=");
        line.push_str(&sanitize_display(error));
    }
    line
}

fn format_time(value: Option<u64>, timezone: &str) -> String {
    match value {
        Some(ms) => format!("{} ({} ms)", calculator::format_local_ms(ms, timezone), ms),
        None => NONE_VALUE.to_owned(),
    }
}

fn summarize_prompt(prompt: &str) -> String {
    let mut summary = String::new();
    let mut count = 0usize;
    let mut truncated = false;
    for word in prompt.split_whitespace() {
        if count >= MAX_CRON_PROMPT_PREVIEW_CHARS {
            truncated = true;
            break;
        }
        if !summary.is_empty() {
            summary.push(' ');
            count += 1;
        }
        for ch in word.chars() {
            if count >= MAX_CRON_PROMPT_PREVIEW_CHARS {
                truncated = true;
                break;
            }
            summary.push(ch);
            count += 1;
        }
        if truncated {
            break;
        }
    }
    if truncated {
        summary.push_str(ELLIPSIS);
    }
    summary
}

fn sanitize_display(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}

pub(super) fn format_expires(schedule: &CronSchedule) -> String {
    match schedule.expires_at_ms {
        Some(ms) => format!(
            "{} ({} ms)",
            calculator::format_local_ms(ms, &schedule.timezone),
            ms
        ),
        None => NEVER_EXPIRES.to_owned(),
    }
}
