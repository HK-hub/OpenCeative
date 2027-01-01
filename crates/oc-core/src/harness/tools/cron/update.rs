//! `cron_update` 工具：更新当前会话拥有的一条未完成定时任务并重算下次触发。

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
    CronError, CronScheduler, CronUpdateRequest, MAX_CRON_EXPRESSION_CHARS, MAX_CRON_NAME_CHARS,
    MAX_CRON_PROMPT_CHARS,
};

const EMPTY_ID: &str = "id 不能为空";
const EMPTY_FIELD: &str = "至少提供一个要更新的字段";

#[derive(Debug, Clone, Deserialize)]
struct CronUpdateArgs {
    id: String,
    #[serde(default)]
    cron: Option<String>,
    #[serde(default)]
    prompt: Option<String>,
    #[serde(default)]
    recurring: Option<bool>,
    #[serde(default)]
    timezone: Option<String>,
    #[serde(default)]
    name: Option<String>,
}

/// 定时任务更新工具。
pub struct CronUpdateTool {
    scheduler: Weak<dyn CronScheduler>,
}

impl CronUpdateTool {
    /// 以调度器弱引用创建工具。
    pub fn new(scheduler: &Arc<dyn CronScheduler>) -> Self {
        Self {
            scheduler: Arc::downgrade(scheduler),
        }
    }
}

impl Tool for CronUpdateTool {
    fn name(&self) -> &str {
        tool_names::CRON_UPDATE
    }

    fn description(&self) -> &str {
        "更新当前会话拥有的一条未完成定时任务（按调度 id）；仅修改提供的字段（cron/prompt/recurring/timezone/name），活跃任务会按新表达式与当前时间重算下一次触发，已完成或已过期任务返回错误。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "minLength": 1, "description": "要更新的定时任务 id"},
                "cron": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_EXPRESSION_CHARS,
                    "description": "新的 5 字段 POSIX/Vixie cron 表达式"
                },
                "prompt": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_PROMPT_CHARS,
                    "description": "新的自包含任务提示词"
                },
                "recurring": {
                    "type": "boolean",
                    "description": "新的周期标记；true 为周期任务，false 为一次性任务"
                },
                "timezone": {
                    "type": "string",
                    "description": "新的 IANA 时区名（例如 Asia/Shanghai）"
                },
                "name": {
                    "type": "string",
                    "minLength": 1,
                    "maxLength": MAX_CRON_NAME_CHARS,
                    "description": "新的任务名称"
                }
            },
            "required": ["id"],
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
            let args: CronUpdateArgs = parse_arguments(arguments)?;
            let id = args.id.trim();
            if id.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            if args.cron.is_none()
                && args.prompt.is_none()
                && args.recurring.is_none()
                && args.timezone.is_none()
                && args.name.is_none()
            {
                return Err(ToolError::InvalidArguments(EMPTY_FIELD.to_owned()));
            }
            let scheduler = upgrade_scheduler(&self.scheduler)?;
            let request = CronUpdateRequest {
                session_id,
                schedule_id: id.to_owned(),
                cron: args.cron,
                prompt: args.prompt,
                recurring: args.recurring,
                timezone: args.timezone,
                name: args.name,
            };
            match scheduler.update(request).await {
                Ok(schedule) => Ok(ToolOutput::success(format::render_updated(&schedule))),
                Err(CronError::NotFound(_)) => Ok(ToolOutput::error(format!(
                    "定时任务不存在或不属于当前会话：{id}"
                ))),
                Err(CronError::InvalidState(reason)) => {
                    Ok(ToolOutput::error(format!("无法更新定时任务：{reason}")))
                }
                Err(error) => Err(map_cron_error(error)),
            }
        })
    }
}
