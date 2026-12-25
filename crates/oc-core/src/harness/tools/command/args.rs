//! `run_command` 参数解析与执行请求校验。

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use crate::harness::execution::{ExecutionMode, TerminalSize};

use super::super::contract::{ToolContext, ToolError};
use super::super::support::{parse_arguments, resolve_workspace_path};

#[derive(Debug, Deserialize)]
pub(super) struct RunCommandArgs {
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    command: Option<String>,
    #[serde(default)]
    cwd: Option<String>,
    #[serde(default)]
    mode: Option<CommandMode>,
    #[serde(default)]
    stdin: Option<String>,
    #[serde(default)]
    cols: Option<u16>,
    #[serde(default)]
    rows: Option<u16>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CommandMode {
    #[default]
    Pipe,
    Pty,
}

pub(super) struct CommandInvocation {
    pub(super) program: String,
    pub(super) args: Vec<String>,
    pub(super) cwd: PathBuf,
    pub(super) mode: ExecutionMode,
    pub(super) stdin: Option<String>,
}

pub(super) fn parse_and_validate(
    context: &ToolContext,
    arguments: Value,
) -> Result<CommandInvocation, ToolError> {
    let args: RunCommandArgs = parse_arguments(arguments)?;
    validate_command(context, args)
}

fn validate_command(
    context: &ToolContext,
    args: RunCommandArgs,
) -> Result<CommandInvocation, ToolError> {
    let RunCommandArgs {
        program,
        args: extra_args,
        command,
        cwd,
        mode,
        stdin,
        cols,
        rows,
    } = args;
    let cwd = resolve_cwd(context, cwd.as_deref())?;
    let mode = resolve_mode(context, mode, cols, rows)?;
    let (program, program_args) = resolve_program(context, program, command, extra_args)?;
    Ok(CommandInvocation {
        program,
        args: program_args,
        cwd,
        mode,
        stdin,
    })
}

fn resolve_cwd(context: &ToolContext, cwd: Option<&str>) -> Result<PathBuf, ToolError> {
    let cwd = match cwd {
        Some(path) => resolve_workspace_path(&context.cwd, path)?,
        None => context.cwd.clone(),
    };
    if !cwd.is_dir() {
        return Err(ToolError::NotAFile(cwd.to_string_lossy().into_owned()));
    }
    Ok(cwd)
}

fn resolve_mode(
    context: &ToolContext,
    mode: Option<CommandMode>,
    cols: Option<u16>,
    rows: Option<u16>,
) -> Result<ExecutionMode, ToolError> {
    match mode.unwrap_or_default() {
        CommandMode::Pipe => {
            if cols.is_some() || rows.is_some() {
                return Err(ToolError::InvalidArguments(
                    "cols/rows 仅 pty 模式支持".to_owned(),
                ));
            }
            Ok(ExecutionMode::Pipe)
        }
        CommandMode::Pty => {
            let cols = cols.unwrap_or(context.settings.command_pty_cols);
            let rows = rows.unwrap_or(context.settings.command_pty_rows);
            let size = TerminalSize::new(cols, rows)
                .map_err(|error| ToolError::InvalidArguments(error.to_string()))?;
            Ok(ExecutionMode::Pty(size))
        }
    }
}

fn resolve_program(
    context: &ToolContext,
    program: Option<String>,
    command: Option<String>,
    extra_args: Vec<String>,
) -> Result<(String, Vec<String>), ToolError> {
    match (program, command) {
        (Some(program), None) => {
            if program.trim().is_empty() {
                return Err(ToolError::InvalidArguments("program 不能为空".to_owned()));
            }
            Ok((program, extra_args))
        }
        (None, Some(command)) => resolve_shell_command(context, &command, &extra_args),
        (Some(_), Some(_)) => Err(ToolError::InvalidArguments(
            "program 与 command 只能提供一个".to_owned(),
        )),
        (None, None) => Err(ToolError::InvalidArguments(
            "必须提供 program 或 command".to_owned(),
        )),
    }
}

fn resolve_shell_command(
    context: &ToolContext,
    command: &str,
    extra_args: &[String],
) -> Result<(String, Vec<String>), ToolError> {
    if command.trim().is_empty() {
        return Err(ToolError::InvalidArguments("command 不能为空".to_owned()));
    }
    if !extra_args.is_empty() {
        return Err(ToolError::InvalidArguments(
            "command 模式不接受 args；请直接写入 command 字符串".to_owned(),
        ));
    }
    let resolved = context
        .shell_resolver
        .resolve(
            context.settings.command_shell,
            context.settings.command_shell_path.as_deref(),
        )
        .map_err(|error| {
            ToolError::ExecutionEnvironment(format!("终端 shell 解析失败：{error}"))
        })?;
    let program = resolved.program().to_string_lossy().into_owned();
    Ok((program, resolved.command_args(command)))
}
