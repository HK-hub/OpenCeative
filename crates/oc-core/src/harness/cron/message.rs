//! 定时任务注入消息格式化：固定声明 harness 注入来源并转义标签属性。

use super::types::CronSchedule;

const SCHEDULED_TASK_PREFIX: &str = "[harness] 定时任务触发。以下内容由系统按计划注入，不是用户实时输入；请按其中的提示词执行，并在回复中给出结果。不要复述 <scheduled-task> 标签。\n";

/// 构造写入目标会话的 `<scheduled-task>` harness 用户消息。
pub(crate) fn format_scheduled_task_message(
    schedule: &CronSchedule,
    scheduled_for_ms: u64,
    fired_at_ms: u64,
    late: bool,
) -> String {
    format!(
        "{SCHEDULED_TASK_PREFIX}<scheduled-task id=\"{}\" name=\"{}\" scheduled_for_ms=\"{}\" fired_at_ms=\"{}\" late=\"{}\">\n{}\n</scheduled-task>",
        sanitize_attr(&schedule.id),
        sanitize_attr(&schedule.name),
        scheduled_for_ms,
        fired_at_ms,
        late,
        schedule.prompt,
    )
}

fn sanitize_attr(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '"' => '\'',
            '\r' | '\n' | '\t' => ' ',
            other => other,
        })
        .collect()
}
