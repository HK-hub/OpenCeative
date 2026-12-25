//! `run_command` 工具：通过统一执行环境直接启动进程（不经过 shell）。

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::execution::{ExecutionEnvironmentError, ExecutionOutput, ExecutionRequest};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments, resolve_workspace_path, truncate_output};

#[derive(Debug, Deserialize)]
struct RunCommandArgs {
    program: String,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    cwd: Option<String>,
}

/// 直接启动进程的命令工具。
pub struct RunCommandTool;

impl Tool for RunCommandTool {
    fn name(&self) -> &str {
        tool_names::RUN_COMMAND
    }

    fn description(&self) -> &str {
        "在工作区内直接启动进程（不经过 shell），返回退出码与输出。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "program": {"type": "string", "description": "可执行文件名称或路径"},
                "args": {"type": "array", "items": {"type": "string"}, "description": "命令行参数列表"},
                "cwd": {"type": "string", "description": "可选工作区子目录"}
            },
            "required": ["program"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::High
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let args: RunCommandArgs = parse_arguments(arguments)?;
            let (program, args, cwd) = validate_command(context, args)?;
            let output = run_process(context, program, args, cwd).await?;
            let content = format_command_output(&output, context.settings.max_tool_output_chars);
            Ok(ToolOutput {
                content,
                is_error: !output.success,
            })
        })
    }
}

fn validate_command(
    context: &ToolContext,
    args: RunCommandArgs,
) -> Result<(String, Vec<String>, std::path::PathBuf), ToolError> {
    if args.program.trim().is_empty() {
        return Err(ToolError::InvalidArguments("program 不能为空".to_owned()));
    }
    let cwd = match args.cwd.as_deref() {
        Some(path) => resolve_workspace_path(&context.cwd, path)?,
        None => context.cwd.clone(),
    };
    if !cwd.is_dir() {
        return Err(ToolError::NotAFile(cwd.to_string_lossy().into_owned()));
    }
    Ok((args.program, args.args, cwd))
}

async fn run_process(
    context: &ToolContext,
    program: String,
    args: Vec<String>,
    cwd: std::path::PathBuf,
) -> Result<ExecutionOutput, ToolError> {
    let prepared = context
        .execution
        .prepare(ExecutionRequest {
            program,
            args,
            cwd,
            timeout_ms: context.settings.command_timeout_ms,
        })
        .map_err(map_execution_error)?;
    let handle = context
        .execution
        .spawn(prepared, context.cancel.clone())
        .await
        .map_err(map_execution_error)?;
    handle
        .wait(context.cancel.clone())
        .await
        .map_err(map_execution_error)
}

fn format_command_output(output: &ExecutionOutput, max_chars: usize) -> String {
    let raw = format!(
        "exit_code={}\nstdout:\n{}\nstderr:\n{}",
        output
            .exit_code
            .map_or_else(|| "null".to_owned(), |value| value.to_string()),
        output.stdout,
        output.stderr
    );
    truncate_output(raw, max_chars)
}

fn map_execution_error(error: ExecutionEnvironmentError) -> ToolError {
    match error {
        ExecutionEnvironmentError::Cancelled => ToolError::Cancelled,
        ExecutionEnvironmentError::Timeout(milliseconds) => ToolError::Timeout(milliseconds),
        other => ToolError::ExecutionEnvironment(other.to_string()),
    }
}
