//! `tool_search` 查询解析、候选筛选与激活逻辑。

use std::collections::BTreeSet;

use crate::harness::discovery::{SearchDocument, TextRanker};

use super::super::activation::ToolActivation;
use super::super::catalog::{ToolCatalogEntry, ToolExposurePolicy};
use super::constants::{MAX_SELECT_NAMES, REQUIRED_PREFIX, SELECT_PREFIX};
use super::render::summarize;
use oc_protocol::tools;

/// 输出中的单个工具摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ToolSummary {
    /// 工具名称。
    pub name: String,
    /// 单行摘要。
    pub summary: String,
}

/// 一次搜索的结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct SearchOutcome {
    /// 本次新激活的工具。
    pub loaded: Vec<ToolSummary>,
    /// 已经可用（已激活或 eager）的工具。
    pub already: Vec<ToolSummary>,
    /// 未找到的请求名称（仅精确选择）。
    pub missing: Vec<String>,
    /// 因 limit 截断未加载的名称（仅精确选择）。
    pub truncated_names: Vec<String>,
    /// 未在输出中展开的剩余匹配数量（前缀匹配）。
    pub truncated_count: usize,
    /// 当前允许搜索的未激活延迟工具总数。
    pub total_deferred: usize,
}

/// 搜索所需的端口与快照集合。
pub(super) struct SearchContext<'a> {
    /// 已按允许列表过滤的目录条目。
    pub entries: &'a [ToolCatalogEntry],
    /// 延迟策略。
    pub policy: &'a ToolExposurePolicy,
    /// 当前 turn 激活状态。
    pub activation: &'a dyn ToolActivation,
    /// 文本排序器。
    pub ranker: &'a dyn TextRanker,
}

/// 执行一次搜索并激活命中工具。
pub(super) fn search(context: &SearchContext<'_>, query: &str, limit: usize) -> SearchOutcome {
    let deferred: Vec<&ToolCatalogEntry> = context
        .entries
        .iter()
        .filter(|entry| {
            entry.definition.name != tools::TOOL_SEARCH && context.policy.is_deferred(entry)
        })
        .collect();
    let pending: Vec<&ToolCatalogEntry> = deferred
        .iter()
        .copied()
        .filter(|entry| !context.activation.is_active(&entry.definition.name))
        .collect();
    let mut outcome = SearchOutcome {
        total_deferred: pending.len(),
        ..SearchOutcome::default()
    };
    let trimmed = query.trim();
    if let Some(rest) = strip_prefix_ignore_ascii_case(trimmed, SELECT_PREFIX) {
        search_select(context, &deferred, rest, limit, &mut outcome);
    } else if trimmed
        .get(..crate::harness::mcp::MCP_TOOL_PREFIX.len())
        .is_some_and(|prefix| {
            prefix.eq_ignore_ascii_case(crate::harness::mcp::MCP_TOOL_PREFIX)
                && trimmed.len() > crate::harness::mcp::MCP_TOOL_PREFIX.len()
        })
    {
        search_prefix(context, &pending, trimmed, limit, &mut outcome);
    } else {
        search_keywords(context, &pending, trimmed, limit, &mut outcome);
    }
    outcome
}

fn search_select(
    context: &SearchContext<'_>,
    deferred: &[&ToolCatalogEntry],
    selector: &str,
    limit: usize,
    outcome: &mut SearchOutcome,
) {
    let requested = parse_select_names(selector);
    let mut seen = BTreeSet::new();
    let mut processed = 0usize;
    for name in requested {
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        if processed >= MAX_SELECT_NAMES {
            outcome.truncated_count = outcome.truncated_count.saturating_add(1);
            continue;
        }
        processed += 1;
        classify_selected(context, deferred, &name, limit, outcome);
    }
}

fn classify_selected(
    context: &SearchContext<'_>,
    deferred: &[&ToolCatalogEntry],
    requested: &str,
    limit: usize,
    outcome: &mut SearchOutcome,
) {
    let deferred_match = deferred
        .iter()
        .copied()
        .find(|entry| entry.definition.name.eq_ignore_ascii_case(requested));
    if let Some(entry) = deferred_match {
        let name = entry.definition.name.clone();
        if context.activation.is_active(&name) {
            outcome.already.push(summary_of(entry));
        } else if outcome.loaded.len() < limit {
            context.activation.activate(std::slice::from_ref(&name));
            outcome.loaded.push(summary_of(entry));
        } else {
            outcome.truncated_names.push(name);
        }
        return;
    }
    let eager_match = context.entries.iter().find(|entry| {
        entry.definition.name != tools::TOOL_SEARCH
            && !context.policy.is_deferred(entry)
            && entry.definition.name.eq_ignore_ascii_case(requested)
    });
    if let Some(entry) = eager_match {
        outcome.already.push(summary_of(entry));
    } else {
        outcome.missing.push(requested.to_owned());
    }
}

fn search_prefix(
    context: &SearchContext<'_>,
    pending: &[&ToolCatalogEntry],
    prefix: &str,
    limit: usize,
    outcome: &mut SearchOutcome,
) {
    let lowercase_prefix = prefix.to_ascii_lowercase();
    let matches: Vec<&ToolCatalogEntry> = pending
        .iter()
        .copied()
        .filter(|entry| {
            entry
                .definition
                .name
                .to_ascii_lowercase()
                .starts_with(&lowercase_prefix)
        })
        .collect();
    let (selected, remaining) = matches.split_at(matches.len().min(limit));
    let names: Vec<String> = selected
        .iter()
        .map(|entry| entry.definition.name.clone())
        .collect();
    if !names.is_empty() {
        context.activation.activate(&names);
        outcome
            .loaded
            .extend(selected.iter().map(|entry| summary_of(entry)));
    }
    outcome.truncated_count = remaining.len();
}

fn search_keywords(
    context: &SearchContext<'_>,
    pending: &[&ToolCatalogEntry],
    query: &str,
    limit: usize,
    outcome: &mut SearchOutcome,
) {
    if let Some(exact) = context.entries.iter().find(|entry| {
        entry.definition.name != tools::TOOL_SEARCH
            && entry.definition.name.eq_ignore_ascii_case(query)
    }) {
        let name = exact.definition.name.clone();
        if context.policy.is_deferred(exact) && !context.activation.is_active(&name) {
            context.activation.activate(std::slice::from_ref(&name));
            outcome.loaded.push(summary_of(exact));
        } else {
            outcome.already.push(summary_of(exact));
        }
        return;
    }
    let (required, optional_query) = split_required_terms(query);
    let filtered: Vec<&ToolCatalogEntry> = if required.is_empty() {
        pending.to_vec()
    } else {
        pending
            .iter()
            .copied()
            .filter(|entry| required.iter().all(|term| contains_term(entry, term)))
            .collect()
    };
    let documents: Vec<SearchDocument> = filtered
        .iter()
        .map(|entry| SearchDocument {
            id: entry.definition.name.clone(),
            title: entry.definition.name.clone(),
            description: entry.definition.description.clone(),
            keywords: entry.search_hint.clone(),
        })
        .collect();
    let rank_query = optional_query.join(" ");
    let mut matched_ids: Vec<String> = if rank_query.trim().is_empty() {
        filtered
            .iter()
            .take(limit)
            .map(|entry| entry.definition.name.clone())
            .collect()
    } else {
        context
            .ranker
            .rank(&rank_query, &documents, limit)
            .into_iter()
            .map(|hit| hit.id)
            .collect()
    };
    if matched_ids.is_empty() && !rank_query.trim().is_empty() {
        matched_ids = substring_fallback(&filtered, &rank_query, limit);
    }
    loaded_from_ids(context, &filtered, &matched_ids, outcome);
}

fn loaded_from_ids(
    context: &SearchContext<'_>,
    candidates: &[&ToolCatalogEntry],
    matched_ids: &[String],
    outcome: &mut SearchOutcome,
) {
    let mut names = Vec::new();
    for id in matched_ids {
        if let Some(entry) = candidates
            .iter()
            .copied()
            .find(|entry| entry.definition.name == *id)
        {
            names.push(entry.definition.name.clone());
            outcome.loaded.push(summary_of(entry));
        }
    }
    if !names.is_empty() {
        context.activation.activate(&names);
    }
}

fn summary_of(entry: &ToolCatalogEntry) -> ToolSummary {
    ToolSummary {
        name: entry.definition.name.clone(),
        summary: summarize(&entry.definition.description),
    }
}

fn parse_select_names(selector: &str) -> Vec<String> {
    selector
        .split(',')
        .map(|part| strip_matching_quotes(part.trim()))
        .filter(|name| !name.is_empty())
        .collect()
}

fn strip_matching_quotes(value: &str) -> String {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return value[1..value.len() - 1].trim().to_owned();
        }
    }
    value.to_owned()
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let head = value.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &value[prefix.len()..])
}

fn split_required_terms(query: &str) -> (Vec<String>, Vec<String>) {
    let mut required = Vec::new();
    let mut optional = Vec::new();
    for term in query.split_whitespace() {
        if let Some(rest) = term.strip_prefix(REQUIRED_PREFIX)
            && !rest.is_empty()
        {
            required.push(rest.to_ascii_lowercase());
        } else if !term.is_empty() {
            optional.push(term.to_owned());
        }
    }
    (required, optional)
}

fn contains_term(entry: &ToolCatalogEntry, term: &str) -> bool {
    let haystack = format!(
        "{} {} {}",
        entry.definition.name,
        entry.definition.description,
        entry.search_hint.as_deref().unwrap_or_default()
    )
    .to_ascii_lowercase();
    haystack.contains(term)
}

fn substring_fallback(candidates: &[&ToolCatalogEntry], query: &str, limit: usize) -> Vec<String> {
    let needle = query.trim().to_ascii_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    candidates
        .iter()
        .filter(|entry| contains_term(entry, &needle))
        .map(|entry| entry.definition.name.clone())
        .take(limit)
        .collect()
}
