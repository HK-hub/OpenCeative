//! `read_spill` 工具：按溢出引用分页读取被结果治理截断的完整工具输出。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::domain::repositories::SpillRepository;

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};

const SPILL_ID_PREFIX: &str = "spill:";
const DEFAULT_OFFSET: usize = 0;
const HEADER_RESERVE_CHARS: usize = 200;
const EMPTY_SPILL: &str = "（空内容）";
const MESSAGE_NOT_FOUND: &str = "未找到该溢出内容：";
const MESSAGE_END_REACHED: &str = "已到末尾";

#[derive(Debug, Deserialize)]
struct ReadSpillArgs {
    id: String,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    limit: Option<usize>,
}

/// 溢出内容分页读取工具。
pub struct ReadSpillTool {
    spills: Arc<dyn SpillRepository>,
}

impl ReadSpillTool {
    /// 注入溢出内容仓储端口。
    pub fn new(spills: Arc<dyn SpillRepository>) -> Self {
        Self { spills }
    }
}

impl Tool for ReadSpillTool {
    fn name(&self) -> &str {
        tool_names::READ_SPILL
    }

    fn description(&self) -> &str {
        "分页读取被工具结果治理截断的完整输出（引用格式 spill:<id>）；用 offset/limit 按字符范围继续读取。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "minLength": 1, "description": "工具输出中的溢出引用，如 spill:<id> 或裸 id"},
                "offset": {"type": "integer", "minimum": 0, "description": "起始字符偏移（从 0 开始），默认 0"},
                "limit": {"type": "integer", "minimum": 1, "description": "本次最多返回的字符数；默认按输出上限自动计算"}
            },
            "required": ["id"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: true,
            mutating: false,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: ReadSpillArgs = parse_arguments(arguments)?;
            let id = normalize_spill_id(&args.id)?;
            let Some(content) = self
                .spills
                .load(&id)
                .await
                .map_err(|error| ToolError::Io(error.to_string()))?
            else {
                return Ok(ToolOutput::error(format!("{MESSAGE_NOT_FOUND}{id}")));
            };
            let options =
                SpillPageOptions::from_args(&args, context.settings.max_tool_output_chars);
            Ok(ToolOutput::success(render_page(&id, &content, options)))
        })
    }
}

struct SpillPageOptions {
    offset: usize,
    limit: usize,
}

impl SpillPageOptions {
    fn from_args(args: &ReadSpillArgs, max_output_chars: usize) -> Self {
        let reserve = HEADER_RESERVE_CHARS.min(max_output_chars / 2);
        let max_chunk = max_output_chars.saturating_sub(reserve).max(1);
        let limit = args.limit.unwrap_or(max_chunk).clamp(1, max_chunk);
        Self {
            offset: args.offset.unwrap_or(DEFAULT_OFFSET),
            limit,
        }
    }
}

fn normalize_spill_id(raw: &str) -> Result<String, ToolError> {
    let trimmed = raw.trim();
    let id = trimmed
        .strip_prefix(SPILL_ID_PREFIX)
        .unwrap_or(trimmed)
        .trim();
    if id.is_empty() {
        return Err(ToolError::InvalidArguments("id 不能为空".to_owned()));
    }
    Ok(id.to_owned())
}

fn render_page(id: &str, content: &str, options: SpillPageOptions) -> String {
    let total = content.chars().count();
    let start = options.offset.min(total);
    let end = start.saturating_add(options.limit).min(total);
    let chunk: String = content.chars().skip(start).take(end - start).collect();
    let range_hint = if start >= total {
        format!("{total}..{total} / {total}（{MESSAGE_END_REACHED}）")
    } else if end >= total {
        format!("{start}..{end} / {total}（{MESSAGE_END_REACHED}）")
    } else {
        format!("{start}..{end} / {total}（下一页 offset={end}）")
    };
    let body = if chunk.is_empty() {
        EMPTY_SPILL
    } else {
        &chunk
    };
    format!("溢出内容 id={id}\n字符范围：{range_hint}\n---\n{body}")
}
