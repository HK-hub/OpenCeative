//! `background_output` 工具：按字节偏移增量读取后台任务输出，支持有界等待。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::harness::background::{
    BackgroundOutput, BackgroundTaskManager, MAX_BACKGROUND_MAX_WAIT_MS,
};

const EMPTY_ID: &str = "id 不能为空";
const NOT_FOUND_PREFIX: &str = "后台任务不存在：";
const WAIT_LIMIT_PREFIX: &str = "wait_ms 不能超过配置上限（毫秒）：";
const NO_NEW_OUTPUT: &str = "（无新增输出）";
const LOST_PREFIX_NOTICE: &str = "\n提示：较早输出已超过环形缓冲上限并被丢弃。";
const TRUNCATED_NOTICE: &str = "\n提示：本次输出达到单次字符上限，请使用 next_offset 继续读取。";
/// 估算响应头与提示行占用的字符预算，为正文留出剩余上限。
const OUTPUT_HEADER_RESERVE_CHARS: usize = 256;

#[derive(Debug, Clone, Deserialize)]
struct BackgroundOutputArgs {
    id: String,
    #[serde(default)]
    offset: u64,
    #[serde(default)]
    wait_ms: u64,
}

/// 后台任务增量输出工具。
pub struct BackgroundOutputTool {
    manager: Arc<dyn BackgroundTaskManager>,
}

impl BackgroundOutputTool {
    /// 使用后台任务管理端口创建工具。
    pub fn new(manager: Arc<dyn BackgroundTaskManager>) -> Self {
        Self { manager }
    }
}

impl Tool for BackgroundOutputTool {
    fn name(&self) -> &str {
        tool_names::BACKGROUND_OUTPUT
    }

    fn description(&self) -> &str {
        "增量读取后台任务输出：首次 offset=0，之后传上次返回的 next_offset。可设置 wait_ms 做有限等待，直到出现新输出、任务结束或超时；任务完成时通常会自动注入通知并唤醒会话，因此不要忙等轮询，仅在确实需要当前输出时才使用较长 wait_ms。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "description": "后台任务 id"},
                "offset": {
                    "type": "integer",
                    "minimum": 0,
                    "description": "上次读取返回的 next_offset；首次读取传 0"
                },
                "wait_ms": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": MAX_BACKGROUND_MAX_WAIT_MS,
                    "description": "等待新输出或终态的最长毫秒数；0 表示立即返回当前快照"
                }
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: BackgroundOutputArgs = parse_arguments(arguments)?;
            if args.id.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            let max_wait_ms = context.settings.background.max_wait_ms;
            if args.wait_ms > max_wait_ms {
                return Err(ToolError::InvalidArguments(format!(
                    "{WAIT_LIMIT_PREFIX}{max_wait_ms}"
                )));
            }
            let Some(output) = self
                .manager
                .wait_output(&args.id, args.offset, args.wait_ms)
                .await
                .map_err(|error| ToolError::Background(error.to_string()))?
            else {
                return Ok(ToolOutput::error(format!("{NOT_FOUND_PREFIX}{}", args.id)));
            };
            let rendered = render_output(output, context.settings.max_tool_output_chars);
            Ok(ToolOutput::success(rendered))
        })
    }
}

fn render_output(mut output: BackgroundOutput, max_chars: usize) -> String {
    let max_content_chars = max_chars.saturating_sub(OUTPUT_HEADER_RESERVE_CHARS);
    let truncated = max_content_chars > 0 && output.content.chars().count() > max_content_chars;
    if truncated {
        // 只消费了部分正文时必须相应回退 next_offset，保证后续读取不丢数据。
        let kept: String = output.content.chars().take(max_content_chars).collect();
        let dropped_bytes = output.content.len() - kept.len();
        output.next_offset = output.next_offset.saturating_sub(dropped_bytes as u64);
        output.content = kept;
    }
    let exit_code = output
        .snapshot
        .exit_code
        .map_or_else(|| "null".to_owned(), |code| code.to_string());
    let mut rendered = format!(
        "status={} exit_code={} next_offset={} total_bytes={} lost_prefix={}",
        output.snapshot.status.as_str(),
        exit_code,
        output.next_offset,
        output.snapshot.total_bytes,
        output.lost_prefix
    );
    if output.lost_prefix {
        rendered.push_str(LOST_PREFIX_NOTICE);
    }
    if truncated {
        rendered.push_str(TRUNCATED_NOTICE);
    }
    rendered.push('\n');
    if output.content.is_empty() {
        rendered.push_str(NO_NEW_OUTPUT);
    } else {
        rendered.push_str(&output.content);
    }
    rendered
}
