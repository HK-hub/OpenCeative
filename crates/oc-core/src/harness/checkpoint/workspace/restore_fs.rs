//! 将快照条目原子恢复到工作区文件系统。

use std::path::Path;

use uuid::Uuid;

use crate::harness::checkpoint::error::CheckpointError;

use super::git_io::{TREE_MODE_EXEC, TREE_MODE_SYMLINK, TreeEntry};

pub(super) fn restore_entry(
    workspace: &Path,
    entry: &TreeEntry,
    blob: &[u8],
) -> Result<bool, CheckpointError> {
    let absolute = workspace.join(&entry.path);
    if let Some(parent) = absolute.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| CheckpointError::Workspace(error.to_string()))?;
    }
    if entry.mode == TREE_MODE_SYMLINK {
        let target = String::from_utf8(blob.to_vec())
            .map_err(|_| CheckpointError::Workspace("符号链接目标非 UTF-8".to_owned()))?;
        if absolute.is_dir() {
            return Err(CheckpointError::Workspace("目标是目录".to_owned()));
        }
        if std::fs::symlink_metadata(&absolute).is_ok() {
            std::fs::remove_file(&absolute)
                .map_err(|error| CheckpointError::Workspace(error.to_string()))?;
        }
        create_symlink(&target, &absolute)?;
        return Ok(true);
    }
    if absolute.is_dir() {
        return Err(CheckpointError::Workspace("目标是目录".to_owned()));
    }
    if let Ok(existing) = std::fs::read(&absolute)
        && existing == blob
        && existing_executable(&absolute) == (entry.mode == TREE_MODE_EXEC)
    {
        return Ok(false);
    }
    let temp = absolute.with_file_name(format!(".oc-restore-{}.tmp", Uuid::new_v4()));
    std::fs::write(&temp, blob).map_err(|error| CheckpointError::Workspace(error.to_string()))?;
    set_executable(&temp, entry.mode == TREE_MODE_EXEC)?;
    if std::fs::symlink_metadata(&absolute).is_ok() {
        let _ = std::fs::remove_file(&absolute);
    }
    if let Err(error) = std::fs::rename(&temp, &absolute) {
        let _ = std::fs::remove_file(&temp);
        return Err(CheckpointError::Workspace(error.to_string()));
    }
    Ok(true)
}

fn create_symlink(target: &str, link: &Path) -> Result<(), CheckpointError> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(target, link)
            .map_err(|error| CheckpointError::Workspace(error.to_string()))
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(target, link)
            .map_err(|error| CheckpointError::Workspace(format!("创建符号链接失败：{error}")))
    }
}

fn existing_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        path.metadata()
            .map(|metadata| metadata.permissions().mode() & 0o111 != 0)
            .unwrap_or(false)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        false
    }
}

fn set_executable(path: &Path, executable: bool) -> Result<(), CheckpointError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(metadata) = path.metadata() {
            let mut permissions = metadata.permissions();
            let mode = if executable {
                permissions.mode() | 0o755
            } else {
                permissions.mode() & !0o111
            };
            permissions.set_mode(mode);
            std::fs::set_permissions(path, permissions)
                .map_err(|error| CheckpointError::Workspace(error.to_string()))?;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = (path, executable);
    }
    Ok(())
}
