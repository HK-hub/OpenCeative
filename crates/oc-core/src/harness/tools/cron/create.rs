//! `cron_create` 工具：在当前会话创建一次性或周期定时提示词任务。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_cron_error, require_session, upgrade_scheduler};
use crate::harness::cron::{
    CronCreateRequest, CronScheduler, MAX_CRON_EXPRESSION_CHARS, MAX_CRON_NAME_CHARS,
    MAX_CRON_PROMPT_CHARS,
};

const EMPTY_CRON: &str = "cron 不能为空";
const EMPTY_PROMPT: &str = "prompt 不能为空";
const EMPTY_NAME: &str = "name 不能为空";

#[derive(Debug, Clone, Deserialize)]
struct CronCreateArgs {
    cron: String,
    prompt: String,
    #[serde(default = "default_recurring")]
    recurring: bool,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

fn default_recurring() -> bool {
    true
}

/// 定时任务创建工具。
pub struct CronCreateTool {
    scheduler: Weak<dyn CronScheduler>,
}

impl CronCreateTool {
    /// 以调度器弱引用创建工具（避免与工具注册表形成引用环）。
    pub fn new(scheduler: &Arc<dyn CronScheduler>) -> Self {
        Self {
            scheduler: Arc::downgrade(scheduler),
        }
    }
}

impl Tool for CronCreateTool {
    fn name(&self) -> &str {
        tool_names::CRON_CREATE
    }

    fn description(&self) -> &str {
        "在当前会话创建定时任务。cron 使用标准 5 字段 POSIX/Vixie 表达式（分 时 日 月 周），按 timezone 的本地时间计算；到期后 harness 会向当前会话注入 <scheduled-task> 消息并自动开启一轮 turn 执行 prompt；目标会话已有活动 turn 时本次跳过。recurring=true（默认）为周期任务并受 TTL 自动过期约束，false 为一次性任务。返回任务 id 与实际下一次触发时间。不要用定时任务做秒级或实时监视，需要立即执行请直接在当前 turn 处理。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "cron": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_EXPRESSION_CHARS,
                    "description": "标准 5 字段 POSIX/Vixie cron 表达式（分 时 日 月 周），例如 `0 9 * * 1-5` 表示工作日 9:00"
                },
                "prompt": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_PROMPT_CHARS,
                    "description": "到点后注入当前会话的完整、自包含任务提示词"
                },
                "recurring": {
                    "type": "boolean",
                    "description": "true 为周期任务（默认，默认 30 天自动过期）；false 为一次性任务，触发一次后自动结束"
                },
                "timezone": {
                    "type": "string",
                    "description": "可选 IANA 时区名（例如 Asia/Shanghai）；省略时使用系统本地时区，无法确定时回退 UTC"
                },
                "name": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_NAME_CHARS,
                    "description": "可选任务名称，用于列表与审计；省略时从 prompt 首行派生"
                }
            },
            "required": ["cron", "prompt"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Medium
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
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
            let session_id = require_session(context)?;
            let args: CronCreateArgs = parse_arguments(arguments)?;
            if args.cron.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_CRON.to_owned()));
            }
            if args.prompt.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_PROMPT.to_owned()));
            }
            if args
                .name
                .as_deref()
                .is_some_and(|name| name.trim().is_empty())
            {
                return Err(ToolError::InvalidArguments(EMPTY_NAME.to_owned()));
            }
            let scheduler = upgrade_scheduler(&self.scheduler)?;
            let schedule = scheduler
                .create(CronCreateRequest {
                    session_id,
                    cron: args.cron,
                    prompt: args.prompt,
                    recurring: args.recurring,
                    timezone: args.timezone,
                    name: args.name,
                })
                .await
                .map_err(map_cron_error)?;
            Ok(ToolOutput::success(format::render_created(&schedule)))
        })
    }
}
