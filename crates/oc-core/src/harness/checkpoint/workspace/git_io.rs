//! Git 对象库 I/O：树/Blob 读取、写树、diff 与参数/引用校验。

use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use uuid::Uuid;

use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{
    GIT_SHADOW_BACKEND_ID, SnapshotChange, SnapshotChangeKind, SnapshotRef,
};

use super::git_runner::GitRunner;
use super::policy::CollectedFile;

/// Git 对象库中 `.git` 目录名（工作区扫描与恢复均禁止触碰）。
pub(super) const GIT_DIR_NAME: &str = ".git";
pub(super) const TREE_MODE_FILE: &str = "100644";
pub(super) const TREE_MODE_EXEC: &str = "100755";
pub(super) const TREE_MODE_SYMLINK: &str = "120000";
const INDEX_TEMP_PREFIX: &str = "index-";
const INDEX_TEMP_SUFFIX: &str = ".tmp";
const GIT_DIFF_TREE: &str = "diff-tree";
const GIT_CAT_FILE: &str = "cat-file";
const GIT_LS_TREE: &str = "ls-tree";
const GIT_WRITE_TREE: &str = "write-tree";
const GIT_UPDATE_INDEX: &str = "update-index";
const FLAG_RECURSIVE: &str = "-r";
const FLAG_NO_COMMIT_ID: &str = "--no-commit-id";
const FLAG_NAME_STATUS: &str = "--name-status";
const FLAG_SIZE: &str = "-s";
const FLAG_NUL_TERMINATED: &str = "-z";
const FLAG_ADD: &str = "--add";
const FLAG_INDEX_INFO: &str = "--index-info";
const FLAG_BATCH: &str = "--batch";
const KIND_BLOB: &str = "blob";
const STATUS_ADDED: char = 'A';
const STATUS_DELETED: char = 'D';

pub(super) struct TreeEntry {
    pub(super) path: String,
    pub(super) mode: String,
    pub(super) sha: String,
}

pub(super) fn owned_args(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

pub(super) fn validate_ref(reference: &SnapshotRef) -> Result<(), CheckpointError> {
    if reference.backend != GIT_SHADOW_BACKEND_ID {
        return Err(CheckpointError::InvalidArguments(format!(
            "不支持的工作区快照后端：{}",
            reference.backend
        )));
    }
    let valid = matches!(reference.id.len(), 40 | 64)
        && reference.id.bytes().all(|byte| byte.is_ascii_hexdigit());
    if !valid {
        return Err(CheckpointError::InvalidArguments(
            "工作区快照引用格式无效".to_owned(),
        ));
    }
    Ok(())
}

/// 写入临时索引并生成 Git 树对象的一次性写入器。
pub(super) struct TreeWrite<'a> {
    pub(super) runner: &'a GitRunner,
    pub(super) temp_dir: &'a Path,
    pub(super) workspace: &'a Path,
    pub(super) deadline: Instant,
}

impl TreeWrite<'_> {
    pub(super) fn write_tree(
        self,
        files: &[CollectedFile],
        blobs: &[String],
    ) -> Result<String, CheckpointError> {
        std::fs::create_dir_all(self.temp_dir)
            .map_err(|error| CheckpointError::Workspace(format!("创建临时目录失败：{error}")))?;
        let index_path = self.temp_dir.join(format!(
            "{INDEX_TEMP_PREFIX}{}{INDEX_TEMP_SUFFIX}",
            Uuid::new_v4()
        ));
        let index_info = build_index_info(files, blobs);
        let result = write_tree_with_index(&self, &index_path, &index_info);
        let _ = std::fs::remove_file(&index_path);
        result
    }
}

fn build_index_info(files: &[CollectedFile], blobs: &[String]) -> Vec<u8> {
    let mut info = Vec::new();
    for (file, hash) in files.iter().zip(blobs) {
        info.extend_from_slice(file.mode.as_bytes());
        info.push(b' ');
        info.extend_from_slice(hash.as_bytes());
        info.push(b'\t');
        info.extend_from_slice(file.relative_path.as_bytes());
        info.push(b'\n');
    }
    info
}

fn write_tree_with_index(
    write: &TreeWrite<'_>,
    index_path: &Path,
    index_info: &[u8],
) -> Result<String, CheckpointError> {
    write.runner.run_ok(
        &owned_args(&[GIT_UPDATE_INDEX, FLAG_ADD, FLAG_INDEX_INFO]),
        None,
        Some(index_info),
        Some(index_path),
        write.deadline,
    )?;
    write.runner.run_text(
        &[GIT_WRITE_TREE.to_owned()],
        Some(write.workspace),
        None,
        Some(index_path),
        write.deadline,
    )
}

pub(super) fn diff(
    runner: &GitRunner,
    from: &SnapshotRef,
    to: &SnapshotRef,
    deadline: Instant,
) -> Result<Vec<SnapshotChange>, CheckpointError> {
    let output = runner.run_text(
        &owned_args(&[
            GIT_DIFF_TREE,
            FLAG_RECURSIVE,
            FLAG_NO_COMMIT_ID,
            FLAG_NAME_STATUS,
            &from.id,
            &to.id,
        ]),
        None,
        None,
        None,
        deadline,
    )?;
    let mut changes = Vec::new();
    for line in output.lines() {
        if let Some(change) = parse_diff_line(runner, to, line, deadline) {
            changes.push(change);
        }
    }
    Ok(changes)
}

fn parse_diff_line(
    runner: &GitRunner,
    to: &SnapshotRef,
    line: &str,
    deadline: Instant,
) -> Option<SnapshotChange> {
    let (status, path) = line.split_once('\t')?;
    if path.is_empty() {
        return None;
    }
    let kind = match status.chars().next() {
        Some(STATUS_ADDED) => SnapshotChangeKind::Added,
        Some(STATUS_DELETED) => SnapshotChangeKind::Deleted,
        _ => SnapshotChangeKind::Modified,
    };
    let bytes = if kind == SnapshotChangeKind::Deleted {
        0
    } else {
        let object = format!("{}:{path}", to.id);
        runner
            .run_text(
                &owned_args(&[GIT_CAT_FILE, FLAG_SIZE, &object]),
                None,
                None,
                None,
                deadline,
            )
            .ok()
            .and_then(|value| value.trim().parse::<u64>().ok())
            .unwrap_or(0)
    };
    Some(SnapshotChange {
        path: path.to_owned(),
        kind,
        bytes,
    })
}

pub(super) fn read_tree(
    runner: &GitRunner,
    tree: &str,
    deadline: Instant,
) -> Result<Vec<TreeEntry>, CheckpointError> {
    let output = runner.run_ok(
        &owned_args(&[GIT_LS_TREE, FLAG_RECURSIVE, FLAG_NUL_TERMINATED, tree]),
        None,
        None,
        None,
        deadline,
    )?;
    let mut entries = Vec::new();
    for raw in output
        .split(|byte| *byte == 0)
        .filter(|raw| !raw.is_empty())
    {
        let Some(tab) = raw.iter().position(|byte| *byte == b'\t') else {
            continue;
        };
        let header = String::from_utf8_lossy(&raw[..tab]);
        let path = String::from_utf8(raw[tab + 1..].to_vec())
            .map_err(|_| CheckpointError::Workspace("目标快照包含非 UTF-8 路径".to_owned()))?;
        let mut parts = header.split_ascii_whitespace();
        let Some(mode) = parts.next() else { continue };
        let Some(kind) = parts.next() else { continue };
        let Some(sha) = parts.next() else { continue };
        if kind != KIND_BLOB {
            continue;
        }
        if !matches!(mode, TREE_MODE_FILE | TREE_MODE_EXEC | TREE_MODE_SYMLINK) {
            return Err(CheckpointError::InvalidArguments(format!(
                "不支持恢复的快照条目模式：{mode}"
            )));
        }
        entries.push(TreeEntry {
            path,
            mode: mode.to_owned(),
            sha: sha.to_owned(),
        });
    }
    Ok(entries)
}

pub(super) fn read_blobs(
    runner: &GitRunner,
    shas: &[String],
    deadline: Instant,
) -> Result<HashMap<String, Vec<u8>>, CheckpointError> {
    let mut stdin = Vec::new();
    for sha in shas {
        stdin.extend_from_slice(sha.as_bytes());
        stdin.push(b'\n');
    }
    let output = runner.run_ok(
        &owned_args(&[GIT_CAT_FILE, FLAG_BATCH]),
        None,
        Some(&stdin),
        None,
        deadline,
    )?;
    let mut offset = 0_usize;
    let mut blobs = HashMap::new();
    for expected in shas {
        let newline = output[offset..]
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(|| CheckpointError::Workspace("解析 git cat-file 输出失败".to_owned()))?;
        let header_end = offset + newline;
        let header = std::str::from_utf8(&output[offset..header_end])
            .map_err(|_| CheckpointError::Workspace("git cat-file 头不是 UTF-8".to_owned()))?;
        let mut parts = header.split_ascii_whitespace();
        let sha = parts.next().unwrap_or_default();
        let kind = parts.next().unwrap_or_default();
        let size = parts
            .next()
            .and_then(|value| value.parse::<usize>().ok())
            .ok_or_else(|| CheckpointError::Workspace("git cat-file 大小无效".to_owned()))?;
        if kind != KIND_BLOB || sha != expected {
            return Err(CheckpointError::Workspace(
                "git cat-file 返回对象类型或顺序无效".to_owned(),
            ));
        }
        let start = header_end + 1;
        let end = start
            .checked_add(size)
            .ok_or_else(|| CheckpointError::Workspace("git cat-file 大小溢出".to_owned()))?;
        if end >= output.len() {
            return Err(CheckpointError::Workspace(
                "git cat-file 输出长度不足".to_owned(),
            ));
        }
        blobs.insert(expected.clone(), output[start..end].to_vec());
        offset = end + 1;
    }
    Ok(blobs)
}
