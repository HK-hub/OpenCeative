//! `memory_search` 工具：按查询检索长期记忆并返回排序后的条目。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::memory::{
    DefaultMemoryRanker, ExponentialMemoryDecay, MAX_MEMORY_RECALL_TOP_K, MemoryEntry, MemoryKind,
    MemoryQuery, MemoryRanker, MemoryRetriever, MemoryScope, USER_SCOPE_ID, query_terms,
    recall_scopes,
};

use super::super::contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput,
};
use super::super::support::{check_cancelled, parse_arguments};

const MAX_ENTRY_CONTENT_CHARS: usize = 1_200;
const NO_MATCH: &str = "未找到匹配的长期记忆";
const EMPTY_QUERY: &str = "query 不能为空且必须包含可检索的词";
const SESSION_REQUIRED: &str = "scope=session 需要会话上下文";
const MEMORY_DISABLED: &str = "记忆功能已被配置关闭（memory.enabled=false）";

#[derive(Debug, Deserialize)]
struct MemorySearchArgs {
    query: String,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    kind: Option<String>,
    #[serde(default)]
    limit: Option<usize>,
}

/// 长期记忆搜索工具。
pub struct MemorySearchTool {
    retriever: Arc<dyn MemoryRetriever>,
}

impl MemorySearchTool {
    /// 注入记忆检索端口。
    pub fn new(retriever: Arc<dyn MemoryRetriever>) -> Self {
        Self { retriever }
    }
}

impl Tool for MemorySearchTool {
    fn name(&self) -> &str {
        tool_names::MEMORY_SEARCH
    }

    fn description(&self) -> &str {
        "按查询搜索长期记忆（用户/项目/会话作用域，支持按 kind 过滤）；返回排序后的记忆条目 id、作用域、类型、重要性与正文，便于核实或引用既有记忆。"
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "query": {"type": "string", "minLength": 1, "description": "检索关键词或问题"},
                "scope": {"type": "string", "enum": ["user", "project", "session"], "description": "可选作用域过滤；省略时检索当前会话可见的全部作用域"},
                "kind": {"type": "string", "enum": ["preference", "fact", "decision", "procedure"], "description": "可选记忆类型过滤"},
                "limit": {"type": "integer", "minimum": 1, "maximum": MAX_MEMORY_RECALL_TOP_K, "description": "最多返回条数；默认使用 memory.recall_top_k"}
            },
            "required": ["query"],
            "additionalProperties": false
        })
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
            if !context.settings.memory.enabled {
                return Ok(ToolOutput::error(MEMORY_DISABLED));
            }
            let args: MemorySearchArgs = parse_arguments(arguments)?;
            let terms = query_terms(&args.query);
            if terms.is_empty() {
                return Err(ToolError::InvalidArguments(EMPTY_QUERY.to_owned()));
            }
            let limit = args.limit.unwrap_or(context.settings.memory.recall_top_k);
            if limit == 0 || limit > MAX_MEMORY_RECALL_TOP_K {
                return Err(ToolError::InvalidArguments(format!(
                    "limit 必须在 1..={MAX_MEMORY_RECALL_TOP_K} 范围内"
                )));
            }
            let scopes = resolve_scopes(context, args.scope.as_deref())?;
            let kind = resolve_kind(args.kind.as_deref())?;
            let now_ms = context.clock.now_ms();
            let mut candidates = self
                .retriever
                .retrieve(MemoryQuery {
                    scopes,
                    terms: terms.clone(),
                    limit,
                    include_pinned: true,
                    now_ms,
                })
                .await
                .map_err(|error| ToolError::Memory(error.to_string()))?;
            if let Some(kind) = kind {
                candidates.retain(|entry| entry.kind == kind);
            }
            let ranker = DefaultMemoryRanker::new(ExponentialMemoryDecay::new(
                context.settings.memory.decay_half_life_days,
            ));
            let hits: Vec<_> = ranker
                .rank(candidates, &terms, now_ms)
                .into_iter()
                .take(limit)
                .collect();
            if hits.is_empty() {
                return Ok(ToolOutput::success(NO_MATCH));
            }
            let entries: Vec<MemoryEntry> = hits.into_iter().map(|hit| hit.entry).collect();
            Ok(ToolOutput::success(render_entries(&entries)))
        })
    }
}

fn resolve_scopes(
    context: &ToolContext,
    scope: Option<&str>,
) -> Result<Vec<(MemoryScope, String)>, ToolError> {
    let Some(raw) = scope.map(str::trim).filter(|value| !value.is_empty()) else {
        let project_id = context.cwd.display().to_string();
        let session_id = context
            .session_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());
        // 无会话上下文时省略 session 作用域，避免用空 scope_id 做无意义检索。
        return Ok(match session_id {
            Some(session_id) => recall_scopes(&project_id, session_id),
            None => vec![
                (MemoryScope::User, USER_SCOPE_ID.to_owned()),
                (MemoryScope::Project, project_id),
            ],
        });
    };
    let parsed = MemoryScope::parse(raw)
        .ok_or_else(|| ToolError::InvalidArguments(format!("不支持的作用域：{raw}")))?;
    match parsed {
        MemoryScope::User => Ok(vec![(MemoryScope::User, USER_SCOPE_ID.to_owned())]),
        MemoryScope::Project => Ok(vec![(
            MemoryScope::Project,
            context.cwd.display().to_string(),
        )]),
        MemoryScope::Session => {
            let session_id = context
                .session_id
                .clone()
                .ok_or_else(|| ToolError::InvalidArguments(SESSION_REQUIRED.to_owned()))?;
            Ok(vec![(MemoryScope::Session, session_id)])
        }
    }
}

fn resolve_kind(raw: Option<&str>) -> Result<Option<MemoryKind>, ToolError> {
    match raw.map(str::trim).filter(|value| !value.is_empty()) {
        Some(value) => MemoryKind::parse(value)
            .map(Some)
            .ok_or_else(|| ToolError::InvalidArguments(format!("不支持的记忆类型：{value}"))),
        None => Ok(None),
    }
}

fn render_entries(entries: &[MemoryEntry]) -> String {
    let mut output = format!("找到 {} 条长期记忆：\n", entries.len());
    for entry in entries {
        let content = truncate_chars(&entry.content, MAX_ENTRY_CONTENT_CHARS);
        output.push_str(&format!(
            "- id={} scope={} kind={} importance={} pinned={}\n  内容：{}\n",
            entry.id,
            entry.scope.as_str(),
            entry.kind.as_str(),
            entry.importance,
            entry.pinned,
            content
        ));
    }
    output
}

fn truncate_chars(text: &str, limit: usize) -> String {
    if text.chars().count() <= limit {
        return text.to_owned();
    }
    let mut truncated: String = text.chars().take(limit).collect();
    truncated.push('…');
    truncated
}
