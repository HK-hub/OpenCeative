//! `run_command` 参数解析与执行请求校验。

use std::path::PathBuf;

use serde::Deserialize;
use serde_json::Value;

use crate::harness::execution::{ExecutionMode, TerminalSize};
use crate::harness::settings::MAX_COMMAND_TIMEOUT_MS;

use super::super::contract::{ToolContext, ToolError};
use super::super::support::{parse_arguments, resolve_command_program, resolve_workspace_path};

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
    #[serde(default)]
    timeout_ms: Option<u64>,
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
    pub(super) timeout_ms: u64,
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
        timeout_ms,
    } = args;
    let cwd = resolve_cwd(context, cwd.as_deref())?;
    let mode = resolve_mode(context, mode, cols, rows)?;
    let timeout_ms = resolve_timeout(context, timeout_ms)?;
    let (program, program_args) = resolve_command_program(context, program, command, extra_args)?;
    Ok(CommandInvocation {
        program,
        args: program_args,
        cwd,
        mode,
        stdin,
        timeout_ms,
    })
}

fn resolve_timeout(context: &ToolContext, timeout_ms: Option<u64>) -> Result<u64, ToolError> {
    match timeout_ms {
        Some(0) => Err(ToolError::InvalidArguments(
            "timeout_ms 必须大于 0".to_owned(),
        )),
        Some(value) if value > MAX_COMMAND_TIMEOUT_MS => Err(ToolError::InvalidArguments(format!(
            "timeout_ms 不能超过 {MAX_COMMAND_TIMEOUT_MS}"
        ))),
        Some(value) => Ok(value),
        None => Ok(context.settings.command_timeout_ms),
    }
}

fn resolve_cwd(context: &ToolContext, cwd: Option<&str>) -> Result<PathBuf, ToolError> {
    let cwd = match cwd {
        Some(path) => resolve_workspace_path(&context.cwd, &context.additional_dirs, path)?,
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
