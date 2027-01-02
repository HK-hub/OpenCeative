//! `glob` 工具：基于 ripgrep 引擎匹配工作区文件路径。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::search::{GlobRequest, SearchBackend};

use super::contract::{Tool, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{
    DEFAULT_DIRECTORY, TRUNCATED_SUFFIX, check_cancelled, map_search_error, parse_arguments,
    resolve_workspace_path, truncate_output,
};

#[derive(Debug, Deserialize)]
struct GlobArgs {
    pattern: String,
    #[serde(default)]
    path: Option<String>,
    #[serde(default)]
    hidden: Option<bool>,
    #[serde(default)]
    limit: Option<usize>,
}

/// 文件路径 glob 工具。
pub struct GlobTool {
    search: Arc<dyn SearchBackend>,
}

impl GlobTool {
    /// 使用给定搜索后端创建工具。
    pub fn new(search: Arc<dyn SearchBackend>) -> Self {
        Self { search }
    }
}

impl Tool for GlobTool {
    fn name(&self) -> &str {
        tool_names::GLOB
    }

    fn description(&self) -> &str {
        "按 glob 模式匹配工作区文件路径（ripgrep 引擎，支持 *、?、** 与 ! 排除；默认遵循 .gitignore/.ignore/.rgignore 并跳过隐藏文件）。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "pattern": {"type": "string", "description": "glob 模式，如 src/**/*.rs 或 !**/*.min.js"},
                "path": {"type": "string", "description": "可选工作区子目录，默认根目录"},
                "hidden": {"type": "boolean", "description": "是否包含隐藏文件，默认 false"},
                "limit": {"type": "integer", "minimum": 1, "description": "可选返回文件数上限，默认与最大列表条数一致"}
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
            let args: GlobArgs = parse_arguments(arguments)?;
            if args.pattern.trim().is_empty() {
                return Err(ToolError::InvalidArguments("pattern 不能为空".to_owned()));
            }
            let raw = args.path.as_deref().unwrap_or(DEFAULT_DIRECTORY);
            let root = resolve_workspace_path(&context.cwd, &context.additional_dirs, raw)?;
            let max_entries = context.settings.max_list_entries.max(1);
            let limit = match args.limit {
                Some(0) => {
                    return Err(ToolError::InvalidArguments("limit 必须大于 0".to_owned()));
                }
                Some(limit) => limit.min(max_entries),
                None => max_entries,
            };
            let result = self
                .search
                .glob(
                    GlobRequest {
                        root,
                        pattern: args.pattern,
                        include_hidden: args.hidden.unwrap_or(false),
                        limit,
                    },
                    context.cancel.clone(),
                )
                .await
                .map_err(|error| map_search_error(error, raw))?;
            let mut content = if result.paths.is_empty() {
                "未匹配到文件".to_owned()
            } else {
                result.paths.join("\n")
            };
            if result.truncated {
                content.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncate_output(content, context.settings.max_tool_output_chars),
                is_error: false,
                attachments: Vec::new(),
            })
        })
    }
}
