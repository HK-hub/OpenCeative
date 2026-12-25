//! 策略规则匹配主体：任意工具、工具名、路径前缀与命令前缀。

use oc_protocol::tools;
use serde_json::Value;

use super::types::PolicyInput;

const PROGRAM_ARGUMENT: &str = "program";
const ARGS_ARGUMENT: &str = "args";
const PATH_ARGUMENT: &str = "path";

/// 规则匹配主体。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PolicySubject {
    /// 任意工具。
    AnyTool,
    /// 指定工具。
    Tool(String),
    /// 指定工具的 `path` 参数以该前缀开头。
    ToolPathPrefix {
        /// 工具名称。
        tool: String,
        /// 路径前缀。
        prefix: String,
    },
    /// `run_command` 的可执行文件与前缀参数匹配。
    CommandPrefix {
        /// 可执行文件名。
        program: String,
        /// 参数前缀。
        args_prefix: Vec<String>,
    },
}

impl PolicySubject {
    pub(super) fn matches(&self, input: &PolicyInput) -> bool {
        match self {
            Self::AnyTool => true,
            Self::Tool(name) => input.tool_name == *name,
            Self::ToolPathPrefix { tool, prefix } => {
                input.tool_name == *tool
                    && input
                        .arguments
                        .get(PATH_ARGUMENT)
                        .and_then(Value::as_str)
                        .is_some_and(|path| path.starts_with(prefix.as_str()))
            }
            Self::CommandPrefix {
                program,
                args_prefix,
            } => matches_command(input, program, args_prefix),
        }
    }

    pub(super) fn specificity(&self) -> usize {
        match self {
            Self::AnyTool => 0,
            Self::Tool(_) => 1,
            Self::ToolPathPrefix { prefix, .. } => 2 + prefix.len(),
            Self::CommandPrefix { args_prefix, .. } => 3 + args_prefix.len(),
        }
    }
}

fn matches_command(input: &PolicyInput, program: &str, args_prefix: &[String]) -> bool {
    if input.tool_name != tools::RUN_COMMAND {
        return false;
    }
    let actual_program = input
        .arguments
        .get(PROGRAM_ARGUMENT)
        .and_then(Value::as_str)
        .unwrap_or_default();
    let actual_args: Vec<&str> = input
        .arguments
        .get(ARGS_ARGUMENT)
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    actual_program == program
        && actual_args.len() >= args_prefix.len()
        && actual_args
            .iter()
            .zip(args_prefix.iter())
            .all(|(actual, expected)| actual == expected)
}
