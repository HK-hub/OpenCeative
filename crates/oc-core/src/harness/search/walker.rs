//! ripgrep 遍历器、搜索器与 glob override 的共享构造逻辑。

use std::ffi::OsStr;
use std::io;
use std::path::Path;

use grep_searcher::{BinaryDetection, SearcherBuilder};
use ignore::WalkBuilder;
use ignore::overrides::{Override, OverrideBuilder};
use ignore::types::{Types, TypesBuilder};

use super::types::SearchError;

/// 单行匹配内容最大字符数，超出截断，避免超长行挤占上下文预算。
const MAX_MATCH_LINE_CHARS: usize = 500;
/// 单行截断后缀。
const LINE_TRUNCATE_SUFFIX: &str = "...";
/// 始终跳过的版本库元数据目录名。
const VCS_DIRECTORY_NAMES: [&str; 6] = [".git", ".svn", ".hg", ".bzr", ".jj", ".sl"];
/// ripgrep 兼容的额外忽略文件名。
const RG_IGNORE_FILENAME: &str = ".rgignore";
/// 二进制文件检测哨兵字节。
const BINARY_SENTINEL: u8 = 0;

pub(super) fn metadata_error(error: io::Error, root: &Path) -> SearchError {
    match error.kind() {
        io::ErrorKind::NotFound => SearchError::NotFound(root.to_string_lossy().into_owned()),
        _ => SearchError::Io(error.to_string()),
    }
}

pub(super) fn searcher_builder(
    before_context: usize,
    after_context: usize,
    multiline: bool,
) -> SearcherBuilder {
    let mut builder = SearcherBuilder::new();
    builder
        .line_number(true)
        .before_context(before_context)
        .after_context(after_context)
        .multi_line(multiline)
        .binary_detection(BinaryDetection::quit(BINARY_SENTINEL));
    builder
}

pub(super) fn walk_builder(root: &Path, include_hidden: bool) -> WalkBuilder {
    let mut builder = WalkBuilder::new(root);
    builder
        .hidden(!include_hidden)
        .follow_links(false)
        .ignore(true)
        .git_ignore(true)
        .git_global(true)
        .git_exclude(true)
        .parents(true)
        .require_git(true)
        .add_custom_ignore_filename(RG_IGNORE_FILENAME)
        .filter_entry(|entry| {
            !VCS_DIRECTORY_NAMES
                .iter()
                .any(|name| entry.file_name() == OsStr::new(name))
        });
    builder
}

pub(super) fn build_overrides(root: &Path, pattern: &str) -> Result<Override, SearchError> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Err(SearchError::InvalidGlob("glob 模式不能为空".to_owned()));
    }
    let mut builder = OverrideBuilder::new(root);
    builder
        .add(&normalize_glob_pattern(trimmed))
        .map_err(|error| SearchError::InvalidGlob(error.to_string()))?;
    builder
        .build()
        .map_err(|error| SearchError::InvalidGlob(error.to_string()))
}

pub(super) fn build_overrides_multi(root: &Path, patterns: &str) -> Result<Override, SearchError> {
    let parts = split_glob_patterns(patterns);
    if parts.is_empty() {
        return Err(SearchError::InvalidGlob("glob 模式不能为空".to_owned()));
    }
    let mut builder = OverrideBuilder::new(root);
    for pattern in parts {
        builder
            .add(&normalize_glob_pattern(&pattern))
            .map_err(|error| SearchError::InvalidGlob(error.to_string()))?;
    }
    builder
        .build()
        .map_err(|error| SearchError::InvalidGlob(error.to_string()))
}

fn split_glob_patterns(raw: &str) -> Vec<String> {
    let mut patterns = Vec::new();
    let mut current = String::new();
    let mut brace_depth = 0_usize;
    for character in raw.chars() {
        match character {
            '{' => {
                brace_depth += 1;
                current.push(character);
            }
            '}' => {
                brace_depth = brace_depth.saturating_sub(1);
                current.push(character);
            }
            ',' | ' ' | '\t' | '\n' if brace_depth == 0 => {
                if !current.is_empty() {
                    patterns.push(std::mem::take(&mut current));
                }
            }
            other => current.push(other),
        }
    }
    if !current.is_empty() {
        patterns.push(current);
    }
    patterns
}

fn normalize_glob_pattern(raw: &str) -> String {
    raw.trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .to_owned()
}

pub(super) fn build_types(file_type: Option<&str>) -> Result<Option<Types>, SearchError> {
    let Some(name) = file_type.map(str::trim).filter(|name| !name.is_empty()) else {
        return Ok(None);
    };
    let mut builder = TypesBuilder::new();
    builder.add_defaults();
    builder.select(name);
    builder
        .build()
        .map(Some)
        .map_err(|error| SearchError::InvalidFileType(format!("{name}：{error}")))
}

pub(super) fn truncate_line(line: &str) -> String {
    let line = line.trim_end_matches(['\r', '\n']);
    if line.chars().count() <= MAX_MATCH_LINE_CHARS {
        return line.to_owned();
    }
    let mut truncated: String = line.chars().take(MAX_MATCH_LINE_CHARS).collect();
    truncated.push_str(LINE_TRUNCATE_SUFFIX);
    truncated
}
