//! `grep` 工具：使用 ripgrep 引擎在工作区文件中检索匹配行与上下文。

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::search::{GrepLine, GrepRequest, GrepResult, SearchBackend};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{
    DEFAULT_DIRECTORY, TRUNCATED_SUFFIX, check_cancelled, map_search_error, parse_arguments,
    resolve_workspace_path, truncate_output,
};

/// 单次检索允许的最大上下文行数，防止异常参数放大扫描与输出。
const MAX_GREP_CONTEXT_LINES: usize = 50;
const NO_MATCH_MESSAGE: &str = "未匹配到内容";

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum GrepOutputMode {
    #[default]
    Content,
    FilesWithMatches,
    Count,
}

#[derive(Debug, Deserialize)]
struct GrepArgs {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    glob: Option<String>,
    #[serde(default)]
    case_sensitive: Option<bool>,
    #[serde(default)]
    literal: Option<bool>,
    #[serde(default)]
    context: Option<usize>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default)]
    output_mode: GrepOutputMode,
    #[serde(default)]
    multiline: Option<bool>,
    #[serde(default, rename = "type")]
    file_type: Option<String>,
    #[serde(default)]
    head_limit: Option<usize>,
}

/// 内容检索工具。
pub struct GrepTool {
    search: Arc<dyn SearchBackend>,
}

impl GrepTool {
    /// 使用给定搜索后端创建工具。
    pub fn new(search: Arc<dyn SearchBackend>) -> Self {
        Self { search }
    }
}

impl Tool for GrepTool {
    fn name(&self) -> &str {
        tool_names::GREP
    }

    fn description(&self) -> &str {
        "使用 ripgrep 引擎在工作区文件中按正则（默认）或字面文本检索匹配行，返回 路径:行号: 内容；默认遵循 .gitignore/.ignore/.rgignore。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "正则表达式或字面文本"},
                "path": {"type": "string", "description": "可选工作区文件或子目录，默认根目录"},
                "glob": {"type": "string", "description": "可选文件 glob 过滤，如 **/*.rs 或 !**/*.min.js"},
                "case_sensitive": {"type": "boolean", "description": "是否区分大小写，默认 true"},
                "literal": {"type": "boolean", "description": "是否按字面文本而非正则匹配，默认 false"},
                "context": {"type": "integer", "description": "匹配前后上下文行数，默认 0", "minimum": 0},
                "hidden": {"type": "boolean", "description": "是否包含隐藏文件，默认 true"},
                "output_mode": {"type": "string", "enum": ["content", "files_with_matches", "count"], "description": "输出模式，默认 content"},
                "multiline": {"type": "boolean", "description": "是否启用跨行正则，默认 false"},
                "type": {"type": "string", "description": "可选 ripgrep 文件类型，如 rust、py、ts"},
                "head_limit": {"type": "integer", "minimum": 1, "description": "可选返回行数上限"}
            },
            "required": ["pattern"],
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
            let args: GrepArgs = parse_arguments(arguments)?;
            if args.pattern.trim().is_empty() {
                return Err(ToolError::InvalidArguments("pattern 不能为空".to_owned()));
            }
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let root = resolve_workspace_path(&context.cwd, raw)?;
            let result = self
                .search
                .grep(
                    GrepRequest {
                        root,
                        pattern: args.pattern,
                        literal: args.literal.unwrap_or(false),
                        multiline: args.multiline.unwrap_or(false),
                        file_type: args.file_type,
                        case_sensitive: args.case_sensitive.unwrap_or(true),
                        glob: args.glob,
                        context: args.context.unwrap_or(0).min(MAX_GREP_CONTEXT_LINES),
                        limit: args
                            .head_limit
                            .unwrap_or(context.settings.max_list_entries)
                            .clamp(1, context.settings.max_list_entries),
                        include_hidden: args.hidden.unwrap_or(true),
                    },
                    context.cancel.clone(),
                )
                .await
                .map_err(|error| map_search_error(error, raw))?;
            let mut content = format_grep_result(&result, args.output_mode);
            if result.truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncate_output(content, context.settings.max_tool_output_chars),
                is_error: false,
            })
        })
    }
}

fn format_grep_result(result: &GrepResult, mode: GrepOutputMode) -> String {
    if result.lines.is_empty() {
        return NO_MATCH_MESSAGE.to_owned();
    }
    match mode {
        GrepOutputMode::Content => result
            .lines
            .iter()
            .map(format_grep_line)
            .collect::<Vec<_>>()
            .join("\n"),
        GrepOutputMode::FilesWithMatches => {
            let paths: Vec<&str> = result
                .lines
                .iter()
                .filter(|line| line.is_match)
                .map(|line| line.path.as_str())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if paths.is_empty() {
                NO_MATCH_MESSAGE.to_owned()
            } else {
                paths.join("\n")
            }
        }
        GrepOutputMode::Count => {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for line in result.lines.iter().filter(|line| line.is_match) {
                *counts.entry(line.path.as_str()).or_insert(0) += 1;
            }
            if counts.is_empty() {
                NO_MATCH_MESSAGE.to_owned()
            } else {
                counts
                    .into_iter()
                    .map(|(path, count)| format!("{path}:{count}"))
                    .collect::<Vec<_>>()
                    .join("\n")
            }
        }
    }
}

fn format_grep_line(line: &GrepLine) -> String {
    if line.is_match {
        format!("{}:{}: {}", line.path, line.line_number, line.text)
    } else {
        format!("{}-{}- {}", line.path, line.line_number, line.text)
    }
}
