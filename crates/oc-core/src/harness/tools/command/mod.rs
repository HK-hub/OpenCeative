//! `run_command` 工具：直接启动进程，或通过已配置的终端 shell 执行命令。

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::{Value, json};

use crate::harness::execution::{ExecutionEnvironmentError, ExecutionOutput, ExecutionRequest};

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, truncate_output};

mod args;
mod concurrency;

use args::{CommandInvocation, parse_and_validate};

const MODE_PIPE: &str = "pipe";
const MODE_PTY: &str = "pty";

/// 直接启动进程或经终端 shell 执行的命令工具。
pub struct RunCommandTool;

impl Tool for RunCommandTool {
    fn name(&self) -> &str {
        tool_names::RUN_COMMAND
    }

    fn description(&self) -> &str {
        "执行进程命令：提供 program 直接执行 argv（不经 shell）；提供 command 则通过配置的终端 shell 执行命令字符串。支持 pipe 与交互式 PTY 模式。"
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
                    "description": "可选工作区子目录"
                },
                "mode": {
                    "type": "string",
                    "enum": [MODE_PIPE, MODE_PTY],
                    "description": "执行模式：pipe（默认）或 pty 交互终端"
                },
                "stdin": {
                    "type": "string",
                    "description": "可选初始输入；pipe 模式写入后关闭 stdin，PTY 模式按终端按键写入"
                },
                "cols": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 4096,
                    "description": "PTY 列数（仅 pty 模式）"
                },
                "rows": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": 4096,
                    "description": "PTY 行数（仅 pty 模式）"
                },
                "timeout_ms": {
                    "type": "integer",
                    "minimum": 1,
                    "maximum": crate::harness::settings::MAX_COMMAND_TIMEOUT_MS,
                    "description": "可选单次命令超时毫秒数（默认使用配置 command_timeout_ms，上限 10 分钟）"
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
        ApprovalRisk::High
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: false,
            mutating: true,
            network: false,
            process: true,
        }
    }

    fn concurrency_safe(&self, arguments: &Value) -> bool {
        concurrency::is_concurrency_safe(arguments)
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            let invocation = parse_and_validate(context, arguments)?;
            let output = run_process(context, invocation).await?;
            let content = format_command_output(&output, context.settings.max_tool_output_chars);
            Ok(ToolOutput {
                content,
                is_error: !output.success,
                attachments: Vec::new(),
            })
        })
    }
}

async fn run_process(
    context: &ToolContext,
    invocation: CommandInvocation,
) -> Result<ExecutionOutput, ToolError> {
    let prepared = context
        .execution
        .prepare(ExecutionRequest {
            program: invocation.program,
            args: invocation.args,
            cwd: invocation.cwd,
            timeout_ms: Some(invocation.timeout_ms),
            mode: invocation.mode,
            max_output_bytes: context.settings.command_pty_max_capture_bytes,
        })
        .map_err(map_execution_error)?;
    let mut handle = context
        .execution
        .spawn(prepared, context.cancel.clone())
        .await
        .map_err(map_execution_error)?;
    if let Some(stdin) = invocation.stdin {
        handle
            .write_stdin(stdin.as_bytes())
            .await
            .map_err(map_execution_error)?;
    }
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
