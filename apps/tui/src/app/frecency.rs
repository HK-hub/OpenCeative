//! 文件补全 frecency 排序与接受记录。

use std::time::{SystemTime, UNIX_EPOCH};

use oc_protocol::WorkspaceFileMatch;

use super::fuzzy::fuzzy_match;
use super::state::{AppState, CompletionItem};

/// 单个文件的 frecency 加权上限，避免完全压过文本匹配质量。
const FRECENCY_BOOST_CAP: f64 = 8.0;

/// 生成当前查询的 `@` 文件补全项：模糊相关度为主，frecency 为加权。
pub fn file_completion_items(state: &AppState, query: &str) -> Vec<CompletionItem> {
    let session_id = state
        .active
        .as_ref()
        .map(|active| active.session.id.as_str())
        .unwrap_or("");
    let now = now_ms();
    let mut candidates: Vec<(f64, String, &WorkspaceFileMatch)> = state
        .file_search
        .files
        .iter()
        .filter_map(|file| {
            let matched = fuzzy_match(query, &file.path);
            if !matched.matches {
                return None;
            }
            let boost = state
                .settings
                .file_frecency_score(session_id, &file.path, now)
                .min(FRECENCY_BOOST_CAP);
            Some((f64::from(matched.score) - boost, file.path.clone(), file))
        })
        .collect();
    candidates.sort_by(|left, right| {
        left.0
            .total_cmp(&right.0)
            .then_with(|| left.1.cmp(&right.1))
    });
    candidates
        .into_iter()
        .map(|(_, _, file)| CompletionItem {
            label: format!("@{}", file.path),
            detail: file.name.clone(),
            insert: format!("@{}", file.path),
        })
        .collect()
}

/// 记录用户接受了一条文件补全；返回持久化设置是否有变化。
pub fn record_accepted_file(state: &mut AppState, insert: &str) -> bool {
    let Some(session_id) = state
        .active
        .as_ref()
        .map(|active| active.session.id.clone())
    else {
        return false;
    };
    let path = insert.strip_prefix('@').unwrap_or(insert);
    state.settings.record_file_use(&session_id, path, now_ms())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| u64::try_from(duration.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}
