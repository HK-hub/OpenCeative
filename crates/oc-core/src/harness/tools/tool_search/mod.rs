//! `tool_search` 工具：按需搜索并激活延迟工具。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde_json::Value;

use crate::harness::discovery::TextRanker;

use super::catalog::{ToolExposurePolicy, filter_allowed_entries};
use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::{check_cancelled, parse_arguments};

mod args;
mod constants;
mod render;
mod search;
mod settings;

pub use settings::ToolSearchSettings;

use args::ToolSearchArgs;
use constants::{CATALOG_UNAVAILABLE, DISABLED, MAX_LIMIT, MAX_QUERY_CHARS};
use search::SearchContext;

const TOOL_DESCRIPTION: &str = "搜索并按需加载延迟工具（MCP/插件等）。支持 select:<name>[,<name>...] 精确选择、mcp__<server> 列出服务器工具、以及关键词（+term 表示必须包含）。返回匹配工具的名称与摘要，并将其激活用于后续模型调用；未加载前延迟工具不在工具列表中。";

/// 延迟工具发现工具。
pub struct ToolSearchTool {
    ranker: Arc<dyn TextRanker>,
}

impl ToolSearchTool {
    /// 注入文本排序端口。
    pub fn new(ranker: Arc<dyn TextRanker>) -> Self {
        Self { ranker }
    }
}

impl Tool for ToolSearchTool {
    fn name(&self) -> &str {
        tool_names::TOOL_SEARCH
    }

    fn description(&self) -> &str {
        TOOL_DESCRIPTION
    }

    fn parameters_schema(&self) -> Value {
        args::parameters_schema()
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        ToolCapabilities {
            read_only: true,
            mutating: false,
            network: false,
            process: false,
        }
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            check_cancelled(&context.cancel)?;
            if !context.settings.tool_search.enabled {
                return Ok(ToolOutput::error(DISABLED));
            }
            let (query, limit) = parse_request(context, arguments)?;
            Ok(self.search_output(context, &query, limit))
        })
    }
}

impl ToolSearchTool {
    fn search_output(&self, context: &ToolContext, query: &str, limit: usize) -> ToolOutput {
        let Some(catalog) = &context.tool_catalog else {
            return ToolOutput::error(CATALOG_UNAVAILABLE);
        };
        let policy = match ToolExposurePolicy::from_settings(&context.settings.tool_search) {
            Ok(policy) => policy,
            Err(error) => return ToolOutput::error(format!("工具延迟策略无效：{error}")),
        };
        let entries = filter_allowed_entries(catalog.entries(), context.allowed_tools.as_deref());
        let outcome = search::search(
            &SearchContext {
                entries: &entries,
                policy: &policy,
                activation: context.tool_activation.as_ref(),
                ranker: self.ranker.as_ref(),
            },
            query,
            limit,
        );
        tracing::debug!(
            matched = outcome.loaded.len(),
            already = outcome.already.len(),
            "tool_search 完成"
        );
        ToolOutput::success(render::render_outcome(&outcome))
    }
}

fn parse_request(context: &ToolContext, arguments: Value) -> Result<(String, usize), ToolError> {
    let args: ToolSearchArgs = parse_arguments(arguments)?;
    let query = args.query.trim().to_owned();
    if query.is_empty() || query.chars().count() > MAX_QUERY_CHARS {
        return Err(ToolError::InvalidArguments(format!(
            "query 必须非空且不超过 {MAX_QUERY_CHARS} 个字符"
        )));
    }
    let limit = args
        .limit
        .unwrap_or(context.settings.tool_search.default_limit);
    if limit == 0 || limit > MAX_LIMIT {
        return Err(ToolError::InvalidArguments(format!(
            "limit 必须在 1..={MAX_LIMIT} 范围内"
        )));
    }
    Ok((query, limit))
}
