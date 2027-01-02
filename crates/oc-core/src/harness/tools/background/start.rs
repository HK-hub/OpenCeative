//! `background_start` 工具：经执行环境启动长耗时后台进程。

use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{
    check_cancelled, parse_arguments, resolve_command_program, resolve_workspace_path,
};
use crate::harness::background::{BackgroundError, BackgroundStartRequest, BackgroundTaskManager};

const NO_SESSION: &str = "后台任务需要会话上下文";
const EMPTY_PROGRAM: &str = "program 不能为空";
const INVALID_CWD_PREFIX: &str = "cwd 不存在或不是目录：";
const STARTED_PREFIX: &str = "已启动后台任务：id=";

#[derive(Debug, Clone, Deserialize)]
struct BackgroundStartArgs {
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
}

/// 后台任务启动工具。
pub struct BackgroundStartTool {
    manager: Arc<dyn BackgroundTaskManager>,
}

impl BackgroundStartTool {
    /// 使用后台任务管理端口创建工具。
    pub fn new(manager: Arc<dyn BackgroundTaskManager>) -> Self {
        Self { manager }
    }
}

impl Tool for BackgroundStartTool {
    fn name(&self) -> &str {
        tool_names::BACKGROUND_START
    }

    fn description(&self) -> &str {
        "在后台启动长耗时进程并立即返回任务 id，不阻塞当前 turn。提供 program 直接执行 argv，或提供 command 通过配置的终端 shell 执行。拿到 id 后不要忙等轮询：用 background_list / background_output 按需读取，需要等待新输出或结束时用 background_output 的 wait_ms 做有限等待；不再需要的任务用 background_kill 终止。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "program": {
                    "type": "string",
                    "description": "直接执行的可执行文件名称或路径；与 command 互斥"
                },
                "args": {
                    "type": "array",
                    "items": {"type": "string"},
                    "description": "program 的参数列表；command 模式不允许提供"
                },
                "command": {
                    "type": "string",
                    "description": "通过配置的终端 shell 执行的命令字符串；与 program 互斥"
                },
                "cwd": {
                    "type": "string",
                    "description": "可选工作区子目录；默认会话工作目录"
                }
            },
            "oneOf": [
                {"required": ["program"]},
                {"required": ["command"]}
            ],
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
            process: true,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(NO_SESSION.to_owned()))?;
            let args: BackgroundStartArgs = parse_arguments(arguments)?;
            let cwd = resolve_cwd(context, args.cwd.as_deref())?;
            let (program, program_args) =
                resolve_command_program(context, args.program, args.command, args.args)?;
            let request = BackgroundStartRequest {
                session_id,
                program,
                args: program_args,
                cwd,
            };
            let snapshot = self
                .manager
                .start(Arc::clone(&context.execution), request)
                .await
                .map_err(map_background_error)?;
            Ok(ToolOutput::success(format!(
                "{STARTED_PREFIX}{} command={}",
                snapshot.id, snapshot.command
            )))
        })
    }
}

fn resolve_cwd(context: &ToolContext, cwd: Option<&str>) -> Result<PathBuf, ToolError> {
    let resolved = match cwd {
        Some(path) => resolve_workspace_path(&context.cwd, &context.additional_dirs, path)?,
        None => context.cwd.clone(),
    };
    if !resolved.is_dir() {
        return Err(ToolError::InvalidArguments(format!(
            "{INVALID_CWD_PREFIX}{}",
            resolved.display()
        )));
    }
    Ok(resolved)
}

fn map_background_error(error: BackgroundError) -> ToolError {
    match error {
        BackgroundError::EmptyProgram => ToolError::InvalidArguments(EMPTY_PROGRAM.to_owned()),
        BackgroundError::ConcurrencyLimit(_) => ToolError::Background(error.to_string()),
        BackgroundError::Spawn(_) => ToolError::ExecutionEnvironment(error.to_string()),
        BackgroundError::Store(_) => ToolError::Background(error.to_string()),
    }
}
