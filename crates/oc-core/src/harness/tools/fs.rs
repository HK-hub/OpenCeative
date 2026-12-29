//! 工作区文件系统端口与标准库实现。

use std::fs;
use std::io::Read;
use std::path::Path;

use super::contract::ToolError;

/// 路径类型判定结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathKind {
    /// 普通文件（输入路径已规范化，符号链接已解析）。
    File,
    /// 目录。
    Directory,
    /// 路径不存在。
    Missing,
}

/// 目录项摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirEntryInfo {
    /// 文件或目录名。
    pub name: String,
    /// 是否为目录。
    pub is_dir: bool,
}

/// 工作区文件系统端口：文件工具只依赖该接口，便于替换实现与测试。
pub trait WorkspaceFs: Send + Sync {
    /// 返回路径类型。
    fn kind(&self, path: &Path) -> Result<PathKind, ToolError>;
    /// 读取最多 `max_bytes` 字节，返回 `(内容, 是否截断)`。
    fn read_limited(&self, path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), ToolError>;
    /// 读取完整文件字节。
    fn read_all(&self, path: &Path) -> Result<Vec<u8>, ToolError>;
    /// 递归创建父目录并写入完整内容。
    fn write(&self, path: &Path, content: &[u8]) -> Result<(), ToolError>;
    /// 原子写入完整内容；默认退化为 [`Self::write`]，标准实现使用临时文件替换。
    fn write_atomic(&self, path: &Path, content: &[u8]) -> Result<(), ToolError> {
        self.write(path, content)
    }
    /// 删除单个文件。
    fn remove_file(&self, path: &Path) -> Result<(), ToolError>;
    /// 移动或重命名文件。
    fn rename(&self, from: &Path, to: &Path) -> Result<(), ToolError>;
    /// 递归创建目录。
    fn create_dir_all(&self, path: &Path) -> Result<(), ToolError>;
    /// 列出目录项。
    fn list_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, ToolError>;
}

/// 基于标准库的工作区文件系统实现。
#[derive(Debug, Default, Clone, Copy)]
pub struct StdWorkspaceFs;

impl WorkspaceFs for StdWorkspaceFs {
    fn kind(&self, path: &Path) -> Result<PathKind, ToolError> {
        match fs::metadata(path) {
            Ok(metadata) if metadata.is_dir() => Ok(PathKind::Directory),
            Ok(_) => Ok(PathKind::File),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(PathKind::Missing),
            Err(error) => Err(io_error(error)),
        }
    }

    fn read_limited(&self, path: &Path, max_bytes: usize) -> Result<(Vec<u8>, bool), ToolError> {
        let mut file = fs::File::open(path).map_err(io_error)?;
        let mut bytes = Vec::new();
        file.by_ref()
            .take(max_bytes.saturating_add(1) as u64)
            .read_to_end(&mut bytes)
            .map_err(io_error)?;
        let truncated = bytes.len() > max_bytes;
        if truncated {
            bytes.truncate(max_bytes);
        }
        Ok((bytes, truncated))
    }

    fn read_all(&self, path: &Path) -> Result<Vec<u8>, ToolError> {
        fs::read(path).map_err(io_error)
    }

    fn write(&self, path: &Path, content: &[u8]) -> Result<(), ToolError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        fs::write(path, content).map_err(io_error)
    }

    fn write_atomic(&self, path: &Path, content: &[u8]) -> Result<(), ToolError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(io_error)?;
        }
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let temporary = path.with_file_name(format!(".{file_name}.tmp-{}", uuid::Uuid::new_v4()));
        fs::write(&temporary, content).map_err(io_error)?;
        if let Err(error) = fs::rename(&temporary, path) {
            let _ = fs::remove_file(&temporary);
            return Err(io_error(error));
        }
        Ok(())
    }

    fn remove_file(&self, path: &Path) -> Result<(), ToolError> {
        fs::remove_file(path).map_err(io_error)
    }

    fn rename(&self, from: &Path, to: &Path) -> Result<(), ToolError> {
        fs::rename(from, to).map_err(io_error)
    }

    fn create_dir_all(&self, path: &Path) -> Result<(), ToolError> {
        fs::create_dir_all(path).map_err(io_error)
    }

    fn list_dir(&self, path: &Path) -> Result<Vec<DirEntryInfo>, ToolError> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(path).map_err(io_error)? {
            let entry = entry.map_err(io_error)?;
            let is_dir = entry.file_type().map_err(io_error)?.is_dir();
            entries.push(DirEntryInfo {
                name: entry.file_name().to_string_lossy().into_owned(),
                is_dir,
            });
        }
        Ok(entries)
    }
}

fn io_error(error: std::io::Error) -> ToolError {
    ToolError::Io(error.to_string())
}
