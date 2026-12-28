//! `cron_delete` 工具：删除当前会话拥有的定时任务。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};
use super::{map_cron_error, require_session, upgrade_scheduler};
use crate::harness::cron::CronScheduler;

const EMPTY_ID: &str = "id 不能为空";
const DELETED_PREFIX: &str = "已删除定时任务：id=";
const NOT_FOUND_PREFIX: &str = "定时任务不存在或不属于当前会话：";

#[derive(Debug, Clone, Deserialize)]
struct CronDeleteArgs {
    id: String,
}

/// 定时任务删除工具。
pub struct CronDeleteTool {
    scheduler: Weak<dyn CronScheduler>,
}

impl CronDeleteTool {
    /// 以调度器弱引用创建工具。
    pub fn new(scheduler: &Arc<dyn CronScheduler>) -> Self {
        Self {
            scheduler: Arc::downgrade(scheduler),
        }
    }
}

impl Tool for CronDeleteTool {
    fn name(&self) -> &str {
        tool_names::CRON_DELETE
    }

    fn description(&self) -> &str {
        "删除当前会话拥有的一条定时任务及其运行历史（按调度 id）。其他会话的任务不可见也不可删除。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "id": {"type": "string", "minLength": 1, "description": "要删除的定时任务 id"}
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
            let args: CronDeleteArgs = parse_arguments(arguments)?;
            if args.id.trim().is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_ID.to_owned()));
            }
            let scheduler = upgrade_scheduler(&self.scheduler)?;
            let deleted = scheduler
                .delete(&session_id, args.id.trim())
                .await
                .map_err(map_cron_error)?;
            if deleted {
                Ok(ToolOutput::success(format!(
                    "{DELETED_PREFIX}{}",
                    args.id.trim()
                )))
            } else {
                Ok(ToolOutput::error(format!(
                    "{NOT_FOUND_PREFIX}{}",
                    args.id.trim()
                )))
            }
        })
    }
}
