//! 差异查询路径过滤校验：只允许会话工作区内的相对路径。

use std::path::{Component, Path};

use super::error::WorkspaceDiffError;

/// 校验并规范化路径过滤。
///
/// 拒绝空串、绝对路径、Windows 盘符前缀与任何 `..` 组件，防止 git pathspec
/// 被用于读取会话工作目录之外的文件；统一把 `\` 归一为 `/` 后返回。
pub fn validate_path_filter(raw: &str) -> Result<String, WorkspaceDiffError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WorkspaceDiffError::InvalidPath(raw.to_owned()));
    }
    let path = Path::new(trimmed);
    if path.is_absolute() {
        return Err(WorkspaceDiffError::InvalidPath(raw.to_owned()));
    }
    let has_escape = path.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    });
    if has_escape {
        return Err(WorkspaceDiffError::InvalidPath(raw.to_owned()));
    }
    Ok(trimmed.replace('\\', "/"))
}
