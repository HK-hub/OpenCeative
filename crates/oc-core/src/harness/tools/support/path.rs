//! 工作区路径解析：拒绝 `..` 逃逸、符号链接越界与缺失路径回退。

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

use super::super::contract::ToolError;

/// 默认搜索根目录（会话工作区根）。
pub(crate) const DEFAULT_DIRECTORY: &str = ".";

pub(crate) fn resolve_workspace_path(cwd: &Path, raw: &str) -> Result<PathBuf, ToolError> {
    let raw_path = Path::new(raw);
    // 直接拒绝 `..` 组件，配合逐级规范化 root 前缀，避免符号链接/相对路径逃逸。
    if raw_path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
    }

    let canonical_cwd = fs::canonicalize(cwd).map_err(|error| ToolError::Io(error.to_string()))?;
    let candidate = if raw_path.is_absolute() {
        raw_path.to_path_buf()
    } else {
        canonical_cwd.join(raw_path)
    };

    let mut missing: Vec<OsString> = Vec::new();
    let mut current = candidate;
    loop {
        match fs::canonicalize(&current) {
            Ok(mut resolved) => {
                if !resolved.starts_with(&canonical_cwd) {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                }
                for part in missing.iter().rev() {
                    resolved.push(part);
                }
                if !resolved.starts_with(&canonical_cwd) {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let Some(name) = current.file_name() else {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                };
                missing.push(name.to_os_string());
                let Some(parent) = current.parent() else {
                    return Err(ToolError::PathOutsideWorkspace(raw.to_owned()));
                };
                current = parent.to_path_buf();
            }
            Err(error) => return Err(ToolError::Io(error.to_string())),
        }
    }
}
