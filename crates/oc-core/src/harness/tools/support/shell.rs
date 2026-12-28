//! 命令解析辅助：`program` 直接 argv 或 `command` 经配置终端 shell 展开。

use super::super::contract::{ToolContext, ToolError};

/// 解析最终执行的程序与参数。
///
/// - `program` 与 `command` 必须二选一；
/// - `command` 通过 [`ToolContext::shell_resolver`] 按当前配置的 shell 展开为 argv，
///   不做字符串拼接；
/// - 参数校验失败返回 [`ToolError::InvalidArguments`]，shell 解析失败返回
///   [`ToolError::ExecutionEnvironment`]。
pub(crate) fn resolve_command_program(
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
