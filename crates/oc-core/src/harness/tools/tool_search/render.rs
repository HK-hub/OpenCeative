//! `tool_search` 结果渲染与摘要截断。

use super::constants::{
    ALREADY_HEADER, LOADED_HEADER_PREFIX, LOADED_HEADER_SUFFIX, MAX_SUMMARY_CHARS, MISSING_HEADER,
    NO_DEFERRED_TOOLS, NO_MATCH_PREFIX, REMAINING_MATCHES_PREFIX, REMAINING_MATCHES_SUFFIX,
    TRUNCATED_HEADER, TRUNCATED_SUFFIX, UNTRUSTED_NOTICE,
};
use super::search::{SearchOutcome, ToolSummary};

/// 把工具描述压缩为单行摘要。
pub(super) fn summarize(description: &str) -> String {
    let collapsed: String = description.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() <= MAX_SUMMARY_CHARS {
        return collapsed;
    }
    let mut truncated: String = collapsed.chars().take(MAX_SUMMARY_CHARS).collect();
    truncated.push('…');
    truncated
}

/// 渲染搜索结果文本。
pub(super) fn render_outcome(outcome: &SearchOutcome) -> String {
    let mut sections: Vec<String> = Vec::new();
    if !outcome.loaded.is_empty() {
        sections.push(render_summary_section(
            &format!(
                "{LOADED_HEADER_PREFIX}{}{LOADED_HEADER_SUFFIX}",
                outcome.loaded.len()
            ),
            &outcome.loaded,
        ));
    }
    if !outcome.already.is_empty() {
        sections.push(render_summary_section(ALREADY_HEADER, &outcome.already));
    }
    if !outcome.missing.is_empty() {
        sections.push(format!("{MISSING_HEADER}{}", outcome.missing.join(", ")));
    }
    if !outcome.truncated_names.is_empty() {
        sections.push(format!(
            "{TRUNCATED_HEADER}{}{TRUNCATED_SUFFIX}",
            outcome.truncated_names.join(", ")
        ));
    }
    if outcome.truncated_count > 0 {
        sections.push(format!(
            "{REMAINING_MATCHES_PREFIX}{}{REMAINING_MATCHES_SUFFIX}",
            outcome.truncated_count
        ));
    }
    if sections.is_empty() {
        return if outcome.total_deferred == 0 {
            NO_DEFERRED_TOOLS.to_owned()
        } else {
            format!(
                "{NO_MATCH_PREFIX}（当前共 {} 个延迟工具）。可尝试 select:<name>、mcp__<server> 或更具体的关键词。",
                outcome.total_deferred
            )
        };
    }
    sections.push(UNTRUSTED_NOTICE.to_owned());
    sections.join("\n")
}

fn render_summary_section(header: &str, items: &[ToolSummary]) -> String {
    let mut rendered = String::from(header);
    for item in items {
        rendered.push_str("\n- ");
        rendered.push_str(&item.name);
        if !item.summary.is_empty() {
            rendered.push('：');
            rendered.push_str(&item.summary);
        }
    }
    rendered
}
