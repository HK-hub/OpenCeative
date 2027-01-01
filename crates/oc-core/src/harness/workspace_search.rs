//! 工作区文件搜索：为客户端 `@` 文件补全提供只读文件匹配端口。
//!
//! 默认实现复用 ripgrep 引擎同源的 `ignore` crate（遵循 `.gitignore`、跳过 `.git`），
//! 遍历受条目上限约束，避免大仓库阻塞请求线程。

use std::path::Path;

use ignore::WalkBuilder;
use oc_protocol::WorkspaceFileMatch;

/// 默认返回条数。
pub const DEFAULT_WORKSPACE_SEARCH_LIMIT: usize = 50;
/// 允许的最大返回条数。
pub const MAX_WORKSPACE_SEARCH_LIMIT: usize = 200;
/// 单次搜索最多扫描的文件系统条目数。
pub const MAX_WORKSPACE_SCAN_ENTRIES: usize = 50_000;
/// 查询字符串最大字符数。
pub const MAX_WORKSPACE_QUERY_CHARS: usize = 256;

/// 工作区搜索错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WorkspaceSearchError {
    /// 工作区根目录不存在或不是目录。
    #[error("工作区目录不可用：{0}")]
    InvalidRoot(String),
    /// 遍历失败。
    #[error("工作区搜索失败：{0}")]
    Io(String),
}

/// 工作区文件搜索端口。
pub trait WorkspaceFileSearcher: Send + Sync {
    /// 在 `root` 下搜索匹配 `query` 的文件，最多返回 `limit` 条。
    fn search(
        &self,
        root: &Path,
        query: &str,
        limit: usize,
    ) -> Result<Vec<WorkspaceFileMatch>, WorkspaceSearchError>;
}

/// 基于 `ignore` 的默认工作区文件搜索实现。
#[derive(Debug, Default, Clone, Copy)]
pub struct IgnoreWorkspaceFileSearcher;

impl WorkspaceFileSearcher for IgnoreWorkspaceFileSearcher {
    fn search(
        &self,
        root: &Path,
        query: &str,
        limit: usize,
    ) -> Result<Vec<WorkspaceFileMatch>, WorkspaceSearchError> {
        if !root.is_dir() {
            return Err(WorkspaceSearchError::InvalidRoot(
                root.to_string_lossy().into_owned(),
            ));
        }
        let limit = limit.clamp(1, MAX_WORKSPACE_SEARCH_LIMIT);
        let normalized_query = query.trim().to_lowercase();
        let tokens: Vec<&str> = normalized_query.split_whitespace().collect();
        let mut matches = Vec::new();
        let mut scanned = 0_usize;
        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(false)
            .git_ignore(true)
            .git_global(false)
            .git_exclude(true)
            .parents(true)
            .follow_links(false)
            .filter_entry(|entry| entry.file_name() != ".git");
        for entry in builder.build() {
            scanned += 1;
            if scanned > MAX_WORKSPACE_SCAN_ENTRIES {
                break;
            }
            let Ok(entry) = entry else {
                continue;
            };
            let Some(file_type) = entry.file_type() else {
                continue;
            };
            if !file_type.is_file() {
                continue;
            }
            let Some(relative) = relative_slash_path(root, entry.path()) else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let score = score_match(&relative, &name, &normalized_query, &tokens);
            if score > 0 {
                matches.push(WorkspaceFileMatch {
                    path: relative,
                    name,
                    score,
                });
            }
        }
        matches.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.path.cmp(&right.path))
        });
        matches.truncate(limit);
        Ok(matches)
    }
}

fn relative_slash_path(root: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = relative
        .components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect();
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

fn score_match(path: &str, name: &str, query: &str, tokens: &[&str]) -> u32 {
    if query.is_empty() {
        return 1;
    }
    let name_lower = name.to_lowercase();
    let path_lower = path.to_lowercase();
    let base = if name_lower == query {
        1_000
    } else if name_lower.starts_with(query) {
        800
    } else if name_lower.contains(query) {
        600
    } else if path_lower.contains(query) {
        400
    } else if !tokens.is_empty() && tokens.iter().all(|token| path_lower.contains(token)) {
        200
    } else {
        0
    };
    if base == 0 {
        return 0;
    }
    let length_penalty = u32::try_from(path.len()).unwrap_or(u32::MAX).min(99);
    base + (100 - length_penalty)
}
