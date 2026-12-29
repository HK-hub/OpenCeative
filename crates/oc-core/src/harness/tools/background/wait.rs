//! `background_wait` 工具：批量等待后台任务进入终态。

use std::sync::Arc;

use futures_util::future::join_all;
use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::super::support::{check_cancelled, parse_arguments};
use crate::harness::background::{
    BackgroundTaskManager, BackgroundTaskSnapshot, MAX_BACKGROUND_MAX_WAIT_MS,
};

const MAX_BATCH_IDS: usize = 16;
const EMPTY_IDS: &str = "ids 不能为空";
const TOO_MANY_IDS: &str = "ids 数量不能超过 16";
const WAIT_LIMIT_PREFIX: &str = "wait_ms 不能超过配置上限（毫秒）：";
const MISSING_SUFFIX: &str = "not_found";

#[derive(Debug, Deserialize)]
struct BackgroundWaitArgs {
    ids: Vec<String>,
    #[serde(default)]
    wait_ms: u64,
}

/// 后台任务批量等待工具。
pub struct BackgroundWaitTool {
    manager: Arc<dyn BackgroundTaskManager>,
}

impl BackgroundWaitTool {
    /// 注入后台任务管理端口。
    pub fn new(manager: Arc<dyn BackgroundTaskManager>) -> Self {
        Self { manager }
    }
}

impl Tool for BackgroundWaitTool {
    fn name(&self) -> &str {
        tool_names::BACKGROUND_WAIT
    }

    fn description(&self) -> &str {
        "批量等待多个后台任务进入终态（或等待超时），返回每个任务的 id、状态、退出码与输出字节数。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "ids": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_BATCH_IDS,
                    "items": {"type": "string", "minLength": 1},
                    "description": "后台任务 id 列表"
                },
                "wait_ms": {
                    "type": "integer",
                    "minimum": 0,
                    "maximum": MAX_BACKGROUND_MAX_WAIT_MS,
                    "description": "最长等待毫秒数；0 表示立即读取当前状态"
                }
            },
            "required": ["ids"],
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
            let args: BackgroundWaitArgs = parse_arguments(arguments)?;
            if args.ids.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_IDS.to_owned()));
            }
            if args.ids.len() > MAX_BATCH_IDS {
                return Err(ToolError::InvalidArguments(TOO_MANY_IDS.to_owned()));
            }
            let max_wait_ms = context.settings.background.max_wait_ms;
            if args.wait_ms > max_wait_ms {
                return Err(ToolError::InvalidArguments(format!(
                    "{WAIT_LIMIT_PREFIX}{max_wait_ms}"
                )));
            }
            let futures = args.ids.iter().cloned().map(|id| {
                let manager = Arc::clone(&self.manager);
                let wait_ms = args.wait_ms;
                async move { (id.clone(), manager.wait_terminal(&id, wait_ms).await) }
            });
            let results = join_all(futures).await;
            let mut rendered = String::new();
            for (id, result) in results {
                let line = match result {
                    Ok(Some(snapshot)) => render_snapshot(&snapshot),
                    Ok(None) => format!("{id} | {MISSING_SUFFIX}"),
                    Err(error) => format!("{id} | error: {error}"),
                };
                rendered.push_str(&line);
                rendered.push('\n');
            }
            Ok(ToolOutput::success(rendered))
        })
    }
}

fn render_snapshot(snapshot: &BackgroundTaskSnapshot) -> String {
    let exit_code = snapshot
        .exit_code
        .map_or_else(|| "null".to_owned(), |code| code.to_string());
    format!(
        "{} | {} | exit_code={} | total_bytes={}",
        snapshot.id,
        snapshot.status.as_str(),
        exit_code,
        snapshot.total_bytes
    )
}
