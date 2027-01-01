//! 转录搜索：在当前会话转录条目中做大小写不敏感匹配并生成预览。

use oc_client::TranscriptItem;

use super::overlay_state::SearchMatch;
use super::state::AppState;

/// 预览片段最大字符数。
const PREVIEW_CHARS: usize = 72;

/// 在转录中搜索 `query`，返回命中条目与片段。
pub fn search_transcript(state: &AppState, query: &str) -> Vec<SearchMatch> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return Vec::new();
    }
    let Some(active) = state.active.as_ref() else {
        return Vec::new();
    };
    let mut matches = Vec::new();
    for (index, item) in active.projection.transcript.iter().enumerate() {
        let text = item_text(item);
        let haystack = text.to_lowercase();
        let Some(position) = haystack.find(&needle) else {
            continue;
        };
        matches.push(SearchMatch {
            item_index: index,
            preview: preview_around(&text, position, needle.chars().count()),
        });
    }
    matches
}

/// 抽取条目可搜索文本。
fn item_text(item: &TranscriptItem) -> String {
    match item {
        TranscriptItem::User { content, .. } => content.clone(),
        TranscriptItem::Assistant { content, .. } => content.clone(),
        TranscriptItem::Tool {
            name,
            arguments,
            result,
            ..
        } => format!(
            "{name} {arguments} {}",
            result.as_deref().unwrap_or_default()
        ),
        TranscriptItem::Notice { text } | TranscriptItem::Error { text } => text.clone(),
    }
}

fn preview_around(text: &str, byte_position: usize, match_chars: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    let match_start = text[..byte_position].chars().count();
    let start = match_start.saturating_sub(PREVIEW_CHARS / 3);
    let end = (match_start + match_chars + PREVIEW_CHARS).min(chars.len());
    let mut preview: String = chars[start..end].iter().collect();
    preview = preview.replace('\n', " ⏎ ");
    if start > 0 {
        preview.insert(0, '…');
    }
    if end < chars.len() {
        preview.push('…');
    }
    preview
}
