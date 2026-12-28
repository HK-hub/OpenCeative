//! `cron_list` 工具：列出当前会话的定时任务。

use std::sync::{Arc, Weak};

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::Value;

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::check_cancelled;
use super::{format, map_cron_error, require_session, upgrade_scheduler};
use crate::harness::cron::CronScheduler;

/// 定时任务列表工具。
pub struct CronListTool {
    scheduler: Weak<dyn CronScheduler>,
}

impl CronListTool {
    /// 以调度器弱引用创建工具。
    pub fn new(scheduler: &Arc<dyn CronScheduler>) -> Self {
        Self {
            scheduler: Arc::downgrade(scheduler),
        }
    }
}

impl Tool for CronListTool {
    fn name(&self) -> &str {
        tool_names::CRON_LIST
    }

    fn description(&self) -> &str {
        "列出当前会话创建的定时任务及其状态、cron 表达式、时区、下次/上次触发时间、最近结果、运行次数与提示词摘要。"
    }

    fn parameters_schema(&self) -> Value {
        serde_json::json!({"type": "object", "properties": {}, "additionalProperties": false})
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        _arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let session_id = require_session(context)?;
            let scheduler = upgrade_scheduler(&self.scheduler)?;
            let schedules = scheduler.list(&session_id).await.map_err(map_cron_error)?;
            Ok(ToolOutput::success(format::render_list(&schedules)))
        })
    }
}
