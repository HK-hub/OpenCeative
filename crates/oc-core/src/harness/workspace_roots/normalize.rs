//! 会话附加目录规范化实现。

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use super::error::WorkspaceDirError;

/// 单个会话允许配置的最大附加目录数量。
pub const MAX_ADDITIONAL_DIRS: usize = 32;

/// 归一化路径前缀用于前缀比较：Windows 去掉 `\\?\` 逐字前缀，Unix 原样返回。
///
/// `fs::canonicalize` 在 Windows 可能返回 verbatim 路径，而工具参数与模型
/// 输入通常是普通盘符路径；只做前缀比较时两者必须视为同一路径。
pub(crate) fn comparable_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let text = path.to_string_lossy();
        if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = text.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
        if let Some(rest) = text.strip_prefix("//?/UNC/") {
            return PathBuf::from(format!("//{rest}"));
        }
        if let Some(rest) = text.strip_prefix("//?/") {
            return PathBuf::from(rest);
        }
    }
    path.to_path_buf()
}

/// 规范化一个已存在目录，返回规范化绝对路径。
///
/// 空字符串、文件路径、不可访问路径都 fail closed，不做隐式回退。
pub fn canonicalize_existing_dir(raw: &str) -> Result<String, WorkspaceDirError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(WorkspaceDirError::Empty);
    }
    canonicalize_existing_path(Path::new(trimmed), trimmed)
}

fn canonicalize_existing_path(path: &Path, display: &str) -> Result<String, WorkspaceDirError> {
    match fs::metadata(path) {
        Ok(metadata) if !metadata.is_dir() => {
            return Err(WorkspaceDirError::NotDirectory(display.to_owned()));
        }
        Ok(_) => {}
        Err(_) => return Err(WorkspaceDirError::NotAccessible(display.to_owned())),
    }
    let canonical =
        fs::canonicalize(path).map_err(|error| WorkspaceDirError::Io(error.to_string()))?;
    Ok(canonical.to_string_lossy().into_owned())
}

/// 规范化附加目录列表：存在性、目录类型、去重并剔除主工作目录。
///
/// 顺序保持调用方声明顺序；重复项只保留首次出现；主 cwd 与附加目录
/// 同时出现时自动剔除附加项，避免主根在提示词与路径解析中重复。
pub fn normalize_additional_dirs(
    cwd: &Path,
    raw: &[String],
) -> Result<Vec<String>, WorkspaceDirError> {
    if raw.len() > MAX_ADDITIONAL_DIRS {
        return Err(WorkspaceDirError::TooMany {
            max: MAX_ADDITIONAL_DIRS,
        });
    }
    let canonical_cwd_path = fs::canonicalize(cwd)
        .map_err(|_| WorkspaceDirError::NotAccessible(cwd.display().to_string()))?;
    let canonical_cwd = canonical_cwd_path.to_string_lossy().into_owned();
    let mut seen = BTreeSet::new();
    let mut normalized = Vec::with_capacity(raw.len());
    for entry in raw {
        let entry_path = Path::new(entry);
        let candidate = if entry_path.is_absolute() {
            entry_path.to_path_buf()
        } else {
            canonical_cwd_path.join(entry_path)
        };
        let path = canonicalize_existing_path(&candidate, entry)?;
        if path == canonical_cwd {
            continue;
        }
        if seen.insert(path.clone()) {
            normalized.push(path);
        }
    }
    Ok(normalized)
}
