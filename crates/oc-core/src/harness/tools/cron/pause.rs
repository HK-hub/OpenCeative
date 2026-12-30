//! `cron_pause` 工具：暂停当前会话拥有的一条活跃定时任务。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{format, map_cron_error, require_session, upgrade_scheduler};
use crate::harness::cron::{CronError, CronScheduler};

const EMPTY_ID: &str = "id 不能为空";
const NOT_FOUND_PREFIX: &str = "定时任务不存在或不属于当前会话：";

#[derive(Debug, Clone, Deserialize)]
struct CronPauseArgs {
    id: String,
}

/// 定时任务暂停工具。
pub struct CronPauseTool {
    scheduler: Weak<dyn CronScheduler>,
}

impl CronPauseTool {
    /// 以调度器弱引用创建工具。
    pub fn new(scheduler: &Arc<dyn CronScheduler>) -> Self {
        Self {
            scheduler: Arc::downgrade(scheduler),
        }
    }
}

impl Tool for CronPauseTool {
    fn name(&self) -> &str {
        tool_names::CRON_PAUSE
    }

    fn description(&self) -> &str {
        "暂停当前会话拥有的一条活跃定时任务（按调度 id）；已暂停任务幂等返回，已完成或已过期任务返回错误。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "minLength": 1, "description": "要暂停的定时任务 id"}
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
            let args: CronPauseArgs = parse_arguments(arguments)?;
            let id = args.id.trim();
            if id.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            let scheduler = upgrade_scheduler(&self.scheduler)?;
            match scheduler.pause(&session_id, id).await {
                Ok(schedule) => Ok(ToolOutput::success(format::render_paused(&schedule))),
                Err(CronError::NotFound(_)) => {
                    Ok(ToolOutput::error(format!("{NOT_FOUND_PREFIX}{id}")))
                }
                Err(CronError::InvalidState(reason)) => {
                    Ok(ToolOutput::error(format!("无法暂停定时任务：{reason}")))
                }
                Err(error) => Err(map_cron_error(error)),
            }
        })
    }
}
