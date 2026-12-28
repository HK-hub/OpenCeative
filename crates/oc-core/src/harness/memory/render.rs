//! 记忆片段渲染与 token 预算裁剪。

use super::entry::{MemoryHit, MemorySnippet};

/// 注入记忆时的说明前缀；明确记忆可能过期，避免模型盲信。
pub const MEMORY_HEADER: &str = "以下是本地长期记忆，可能不完整或已过期；与当前工作区事实或用户最新指令冲突时，以工作区和用户最新指令为准：";
/// 单条记忆渲染前缀。
const ENTRY_PREFIX: &str = "- ";
/// 渲染作用域标签。
const SCOPE_LABEL_USER: &str = "用户";
/// 渲染项目标签。
const SCOPE_LABEL_PROJECT: &str = "项目";
/// 渲染会话标签。
const SCOPE_LABEL_SESSION: &str = "会话";

/// 把命中转换为注入片段。
pub fn to_snippets(hits: &[MemoryHit]) -> Vec<MemorySnippet> {
    hits.iter()
        .map(|hit| MemorySnippet {
            id: hit.entry.id.clone(),
            scope: hit.entry.scope,
            kind: hit.entry.kind,
            content: hit.entry.content.clone(),
        })
        .collect()
}

/// 按 token 预算截取片段；`estimate` 为单段文本的 token 估算函数。
pub fn within_token_budget<F>(
    snippets: Vec<MemorySnippet>,
    max_tokens: u64,
    estimate: F,
) -> Vec<MemorySnippet>
where
    F: Fn(&str) -> u64,
{
    let mut used = estimate(MEMORY_HEADER);
    let mut kept = Vec::new();
    for snippet in snippets {
        let rendered = render_entry(&snippet);
        let cost = estimate(&rendered);
        if used.saturating_add(cost) > max_tokens && !kept.is_empty() {
            break;
        }
        used = used.saturating_add(cost);
        kept.push(snippet);
    }
    kept
}

/// 把片段渲染为单条系统消息正文。
pub fn render_memory(snippets: &[MemorySnippet]) -> String {
    let mut rendered = String::from(MEMORY_HEADER);
    rendered.push('\n');
    for snippet in snippets {
        rendered.push_str(&render_entry(snippet));
    }
    rendered
}

fn render_entry(snippet: &MemorySnippet) -> String {
    format!(
        "{ENTRY_PREFIX}[{scope}/{kind}] {content}\n",
        scope = scope_label(snippet.scope),
        kind = snippet.kind.as_str(),
        content = snippet.content
    )
}

fn scope_label(scope: super::types::MemoryScope) -> &'static str {
    match scope {
        super::types::MemoryScope::User => SCOPE_LABEL_USER,
        super::types::MemoryScope::Project => SCOPE_LABEL_PROJECT,
        super::types::MemoryScope::Session => SCOPE_LABEL_SESSION,
    }
}
