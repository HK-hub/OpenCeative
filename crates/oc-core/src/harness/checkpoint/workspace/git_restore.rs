//! Git 影子快照恢复辅助：删除目标外路径、读取目标 Blob 与写回工作区。

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::time::Instant;

use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::{RestorePolicy, SnapshotRestoreReport};

use super::git_io::{self, TreeEntry};
use super::git_runner::GitRunner;
use super::policy::collect_restore_paths;
use super::restore_fs;

pub(super) fn delete_removed_paths(
    workspace: &Path,
    tree_entries: &[TreeEntry],
    policy: &RestorePolicy,
    report: &mut SnapshotRestoreReport,
) -> Result<(), CheckpointError> {
    let target_paths: BTreeSet<String> = tree_entries
        .iter()
        .map(|entry| entry.path.clone())
        .collect();
    let current_paths = collect_restore_paths(
        workspace,
        policy.include_ignored_files,
        &policy.exclude_globs,
    )?;
    for path in current_paths {
        if target_paths.contains(&path) {
            continue;
        }
        match std::fs::remove_file(workspace.join(&path)) {
            Ok(()) => report.deleted.push(path),
            Err(_) => report.skipped.push(path),
        }
    }
    Ok(())
}

pub(super) fn read_tree_blobs(
    runner: &GitRunner,
    tree_entries: &[TreeEntry],
    deadline: Instant,
) -> Result<HashMap<String, Vec<u8>>, CheckpointError> {
    let unique_shas: Vec<String> = tree_entries
        .iter()
        .map(|entry| entry.sha.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if unique_shas.is_empty() {
        return Ok(HashMap::new());
    }
    git_io::read_blobs(runner, &unique_shas, deadline)
}

pub(super) fn write_restored_entries(
    workspace: &Path,
    tree_entries: Vec<TreeEntry>,
    blob_map: &HashMap<String, Vec<u8>>,
    report: &mut SnapshotRestoreReport,
) {
    for entry in tree_entries {
        let result = blob_map
            .get(&entry.sha)
            .ok_or_else(|| CheckpointError::Workspace("缺少快照 blob".to_owned()))
            .and_then(|blob| restore_fs::restore_entry(workspace, &entry, blob));
        match result {
            Ok(true) => report.changed.push(entry.path),
            Ok(false) => {}
            Err(_) => report.skipped.push(entry.path),
        }
    }
}
