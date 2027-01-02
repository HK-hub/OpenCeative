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
const DEFAULT_HEAD_LIMIT: usize = 250;
const DEFAULT_OFFSET: usize = 0;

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
    before_context: Option<usize>,
    #[serde(default)]
    after_context: Option<usize>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default)]
    output_mode: GrepOutputMode,
    #[serde(default)]
    multiline: Option<bool>,
    #[serde(default, rename = "type")]
    file_type: Option<String>,
    #[serde(default)]
    line_numbers: Option<bool>,
    #[serde(default)]
    offset: Option<usize>,
    #[serde(default)]
    head_limit: Option<usize>,
}

#[derive(Debug, Clone, Copy)]
struct PageOptions {
    offset: usize,
    limit: usize,
    line_numbers: bool,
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
        "使用 ripgrep 引擎在工作区文件中按正则（默认）或字面文本检索匹配行，返回 路径:行号: 内容；默认遵循 .gitignore/.ignore/.rgignore，可用 glob（支持逗号/空格分隔多个模式）、type、before/after 上下文、output_mode、offset 与 head_limit 收窄结果。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "正则表达式或字面文本"},
                "path": {"type": "string", "description": "可选工作区文件或子目录，默认根目录"},
                "glob": {"type": "string", "description": "可选文件 glob 过滤，支持逗号/空格分隔多个模式，如 **/*.rs,!**/*.min.js"},
                "case_sensitive": {"type": "boolean", "description": "是否区分大小写，默认 true"},
                "literal": {"type": "boolean", "description": "是否按字面文本而非正则匹配，默认 false"},
                "context": {"type": "integer", "description": "匹配前后上下文行数（对称），默认 0", "minimum": 0},
                "before_context": {"type": "integer", "description": "匹配前上下文行数，默认沿用 context", "minimum": 0},
                "after_context": {"type": "integer", "description": "匹配后上下文行数，默认沿用 context", "minimum": 0},
                "hidden": {"type": "boolean", "description": "是否包含隐藏文件，默认 true"},
                "output_mode": {"type": "string", "enum": ["content", "files_with_matches", "count"], "description": "输出模式，默认 content"},
                "multiline": {"type": "boolean", "description": "是否启用跨行正则（支持 . 匹配换行），默认 false"},
                "type": {"type": "string", "description": "可选 ripgrep 文件类型，如 rust、py、ts"},
                "line_numbers": {"type": "boolean", "description": "content 模式是否输出行号，默认 true"},
                "offset": {"type": "integer", "minimum": 0, "description": "跳过前 N 条结果（行或文件），默认 0"},
                "head_limit": {"type": "integer", "minimum": 0, "description": "最多返回条数；默认 250，0 表示尽可能多（受 max_list_entries 上限约束）"}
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
            run_grep(self.search.as_ref(), context, args).await
        })
    }
}

struct GrepPlan {
    request: GrepRequest,
    mode: GrepOutputMode,
    page: PageOptions,
    raw_path: String,
}

async fn run_grep(
    search: &dyn SearchBackend,
    context: &ToolContext,
    args: GrepArgs,
) -> Result<ToolOutput, ToolError> {
    let plan = build_plan(context, args)?;
    let result = search
        .grep(plan.request, context.cancel.clone())
        .await
        .map_err(|error| map_search_error(error, &plan.raw_path))?;
    let (mut content, truncated) = format_grep_result(&result, plan.mode, plan.page);
    if truncated {
        content.push_str(TRUNCATED_SUFFIX);
    }
    Ok(ToolOutput {
        content: truncate_output(content, context.settings.max_tool_output_chars),
        is_error: false,
        attachments: Vec::new(),
    })
}

fn build_plan(context: &ToolContext, args: GrepArgs) -> Result<GrepPlan, ToolError> {
    if args.pattern.trim().is_empty() {
        return Err(ToolError::InvalidArguments("pattern 不能为空".to_owned()));
    }
    let raw_path = args
        .path
        .clone()
        .unwrap_or_else(|| DEFAULT_DIRECTORY.to_owned());
    let root = resolve_workspace_path(&context.cwd, &context.additional_dirs, &raw_path)?;
    let max_entries = context.settings.max_list_entries.max(1);
    let symmetric = args.context.unwrap_or(0).min(MAX_GREP_CONTEXT_LINES);
    let before_context = args
        .before_context
        .unwrap_or(symmetric)
        .min(MAX_GREP_CONTEXT_LINES);
    let after_context = args
        .after_context
        .unwrap_or(symmetric)
        .min(MAX_GREP_CONTEXT_LINES);
    let requested_limit = args.head_limit.unwrap_or(DEFAULT_HEAD_LIMIT);
    let limit = if requested_limit == 0 {
        max_entries
    } else {
        requested_limit.min(max_entries)
    };
    let request = GrepRequest {
        root,
        pattern: args.pattern,
        literal: args.literal.unwrap_or(false),
        multiline: args.multiline.unwrap_or(false),
        file_type: args.file_type,
        case_sensitive: args.case_sensitive.unwrap_or(true),
        glob: args.glob,
        before_context,
        after_context,
        // 先按安全上限取回并按路径/行号排序，再应用 offset/head_limit，保证分页结果确定。
        limit: max_entries,
        include_hidden: args.hidden.unwrap_or(true),
    };
    let page = PageOptions {
        offset: args.offset.unwrap_or(DEFAULT_OFFSET),
        limit,
        line_numbers: args.line_numbers.unwrap_or(true),
    };
    Ok(GrepPlan {
        request,
        mode: args.output_mode,
        page,
        raw_path,
    })
}

fn format_grep_result(
    result: &GrepResult,
    mode: GrepOutputMode,
    page: PageOptions,
) -> (String, bool) {
    if result.lines.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    match mode {
        GrepOutputMode::Content => format_content(result, page),
        GrepOutputMode::FilesWithMatches => format_files(result, page),
        GrepOutputMode::Count => format_counts(result, page),
    }
}

fn format_content(result: &GrepResult, page: PageOptions) -> (String, bool) {
    let total = result.lines.len();
    let selected: Vec<&GrepLine> = result
        .lines
        .iter()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    if selected.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    let truncated = result.truncated || page.offset.saturating_add(selected.len()) < total;
    let content = selected
        .iter()
        .map(|line| format_grep_line(line, page.line_numbers))
        .collect::<Vec<_>>()
        .join("\n");
    (content, truncated)
}

fn format_files(result: &GrepResult, page: PageOptions) -> (String, bool) {
    let paths: Vec<&str> = result
        .lines
        .iter()
        .filter(|line| line.is_match)
        .map(|line| line.path.as_str())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if paths.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    let total = paths.len();
    let selected: Vec<&str> = paths
        .iter()
        .skip(page.offset)
        .take(page.limit)
        .copied()
        .collect();
    if selected.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    let truncated = result.truncated || page.offset.saturating_add(selected.len()) < total;
    (selected.join("\n"), truncated)
}

fn format_counts(result: &GrepResult, page: PageOptions) -> (String, bool) {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for line in result.lines.iter().filter(|line| line.is_match) {
        *counts.entry(line.path.as_str()).or_insert(0) += 1;
    }
    if counts.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    let entries: Vec<(&str, usize)> = counts.into_iter().collect();
    let total = entries.len();
    let selected: Vec<(&str, usize)> = entries
        .into_iter()
        .skip(page.offset)
        .take(page.limit)
        .collect();
    if selected.is_empty() {
        return (NO_MATCH_MESSAGE.to_owned(), result.truncated);
    }
    let truncated = result.truncated || page.offset.saturating_add(selected.len()) < total;
    let content = selected
        .into_iter()
        .map(|(path, count)| format!("{path}:{count}"))
        .collect::<Vec<_>>()
        .join("\n");
    (content, truncated)
}

fn format_grep_line(line: &GrepLine, line_numbers: bool) -> String {
    match (line.is_match, line_numbers) {
        (true, true) => format!("{}:{}: {}", line.path, line.line_number, line.text),
        (true, false) => format!("{}: {}", line.path, line.text),
        (false, true) => format!("{}-{}- {}", line.path, line.line_number, line.text),
        (false, false) => format!("{}- {}", line.path, line.text),
    }
}
