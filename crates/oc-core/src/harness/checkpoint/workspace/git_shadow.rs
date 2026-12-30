//! 隔离 Git 对象库的工作区快照后端：不触碰用户 `.git`，不要求工作区是 Git 仓库。

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::ports::{CheckpointFuture, WorkspaceSnapshotBackend};
use crate::harness::checkpoint::types::{
    GIT_SHADOW_BACKEND_ID, RestorePolicy, SnapshotCapture, SnapshotChange, SnapshotPolicy,
    SnapshotRef, SnapshotRestoreReport,
};

use super::git_io;
use super::git_io::GIT_DIR_NAME;
use super::git_restore::{delete_removed_paths, read_tree_blobs, write_restored_entries};
use super::git_runner::{
    DISABLED, EMPTY, ENV_ASKPASS, ENV_TERMINAL_PROMPT, GIT_PROGRAM, GitRunner,
};
use super::policy::{
    self, collect_workspace, is_excluded, validate_relative_path, validate_workspace,
};

const ENV_APP_DATA: &str = "OPENCREATIVE_APP_DATA";
const APP_DIR_NAME: &str = ".opencreative";
const APP_TEMP_DIR_NAME: &str = "opencreative";
const CHECKPOINT_DIR_NAME: &str = "checkpoints";
const GIT_OBJECT_DIR_NAME: &str = "git";
const TEMP_DIR_NAME: &str = "tmp";
const HEAD_FILE: &str = "HEAD";
const GIT_INIT_ARG: &str = "init";
const GIT_BARE_ARG: &str = "--bare";
const DIFF_TIMEOUT_MS: u64 = 30_000;
const PRUNE_TIMEOUT_MS: u64 = 5_000;
const GC_ARGS: [&str; 3] = ["gc", "--auto", "--quiet"];
const GIT_MKTREE: &str = "mktree";
const GIT_HASH_OBJECT: &str = "hash-object";
const HASH_FLAG_WRITE: &str = "-w";
const HASH_FLAG_NO_FILTERS: &str = "--no-filters";
const HASH_FLAG_STDIN_PATHS: &str = "--stdin-paths";
const HASH_FLAG_STDIN: &str = "--stdin";

static REPO_INIT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// 默认应用数据目录（`OPENCREATIVE_APP_DATA` 可覆盖，否则为 `~/.opencreative`）。
pub fn default_app_data_dir() -> PathBuf {
    if let Some(path) = std::env::var_os(ENV_APP_DATA) {
        return PathBuf::from(path);
    }
    policy::home_dir()
        .map(|home| home.join(APP_DIR_NAME))
        .unwrap_or_else(|| std::env::temp_dir().join(APP_TEMP_DIR_NAME))
}

/// Git 影子快照后端。
#[derive(Clone)]
pub struct GitShadowWorkspaceSnapshotBackend {
    app_data_root: PathBuf,
    git_dir: PathBuf,
    temp_dir: PathBuf,
}

impl GitShadowWorkspaceSnapshotBackend {
    /// 使用应用数据根目录创建后端；对象库位于 `<app-data>/checkpoints/git`。
    pub fn new(app_data_root: PathBuf) -> Self {
        let checkpoints = app_data_root.join(CHECKPOINT_DIR_NAME);
        Self {
            git_dir: checkpoints.join(GIT_OBJECT_DIR_NAME),
            temp_dir: checkpoints.join(TEMP_DIR_NAME),
            app_data_root,
        }
    }

    fn runner(&self) -> GitRunner {
        GitRunner::new(self.git_dir.clone())
    }

    fn ensure_repo(&self) -> Result<(), CheckpointError> {
        if self.git_dir.join(HEAD_FILE).exists() {
            return Ok(());
        }
        let _guard = REPO_INIT_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if self.git_dir.join(HEAD_FILE).exists() {
            return Ok(());
        }
        if let Some(parent) = self.git_dir.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CheckpointError::Workspace(format!("创建检查点目录失败：{error}"))
            })?;
        }
        let output = std::process::Command::new(GIT_PROGRAM)
            .arg(GIT_INIT_ARG)
            .arg(GIT_BARE_ARG)
            .arg(&self.git_dir)
            .env(ENV_TERMINAL_PROMPT, DISABLED)
            .env(ENV_ASKPASS, EMPTY)
            .output()
            .map_err(|error| {
                CheckpointError::Workspace(format!("初始化快照对象库失败：{error}"))
            })?;
        if !output.status.success() {
            return Err(CheckpointError::Workspace(
                "初始化快照对象库失败".to_owned(),
            ));
        }
        Ok(())
    }

    fn capture_blocking(
        &self,
        workspace: &Path,
        policy: &SnapshotPolicy,
    ) -> Result<SnapshotCapture, CheckpointError> {
        let workspace = validate_workspace(workspace, &self.app_data_root)?;
        self.ensure_repo()?;
        let deadline = deadline(policy.operation_timeout_ms);
        let collected = collect_workspace(&workspace, policy)?;
        let runner = self.runner();
        let mut blobs = vec![String::new(); collected.files.len()];
        self.hash_files(&runner, &workspace, &collected, &mut blobs, deadline)?;
        let tree = if collected.files.is_empty() {
            runner.run_text(&[GIT_MKTREE.to_owned()], None, Some(b""), None, deadline)?
        } else {
            git_io::TreeWrite {
                runner: &runner,
                temp_dir: &self.temp_dir,
                workspace: &workspace,
                deadline,
            }
            .write_tree(&collected.files, &blobs)?
        };
        Ok(SnapshotCapture {
            reference: SnapshotRef {
                backend: GIT_SHADOW_BACKEND_ID.to_owned(),
                id: tree,
            },
            file_count: collected.files.len() as u64,
            total_bytes: collected.files.iter().map(|file| file.size).sum(),
            skipped: collected.skipped,
        })
    }

    fn hash_files(
        &self,
        runner: &GitRunner,
        workspace: &Path,
        collected: &policy::CollectedWorkspace,
        blobs: &mut [String],
        deadline: Instant,
    ) -> Result<(), CheckpointError> {
        let regular: Vec<(usize, &str)> = collected
            .files
            .iter()
            .enumerate()
            .filter(|(_, file)| file.symlink_target.is_none())
            .map(|(index, file)| (index, file.relative_path.as_str()))
            .collect();
        hash_regular_files(runner, workspace, &regular, blobs, deadline)?;
        hash_symlinks(runner, workspace, &collected.files, blobs, deadline)
    }

    fn diff_blocking(
        &self,
        from: &SnapshotRef,
        to: &SnapshotRef,
    ) -> Result<Vec<SnapshotChange>, CheckpointError> {
        self.ensure_repo()?;
        git_io::validate_ref(from)?;
        git_io::validate_ref(to)?;
        git_io::diff(&self.runner(), from, to, deadline(DIFF_TIMEOUT_MS))
    }

    fn restore_blocking(
        &self,
        workspace: &Path,
        target: &SnapshotRef,
        policy: &RestorePolicy,
    ) -> Result<SnapshotRestoreReport, CheckpointError> {
        git_io::validate_ref(target)?;
        let workspace = validate_workspace(workspace, &self.app_data_root)?;
        self.ensure_repo()?;
        let deadline = deadline(policy.operation_timeout_ms);
        let exclude = policy::build_exclude_set(&policy.exclude_globs)?;
        let runner = self.runner();
        let tree_entries = git_io::read_tree(&runner, &target.id, deadline)?;
        self.validate_target(&tree_entries, &exclude)?;
        let mut report = SnapshotRestoreReport::default();
        delete_removed_paths(&workspace, &tree_entries, policy, &mut report)?;
        let blob_map = read_tree_blobs(&runner, &tree_entries, deadline)?;
        write_restored_entries(&workspace, tree_entries, &blob_map, &mut report);
        Ok(report)
    }

    fn validate_target(
        &self,
        entries: &[git_io::TreeEntry],
        exclude: &globset::GlobSet,
    ) -> Result<(), CheckpointError> {
        for entry in entries {
            validate_relative_path(&entry.path)?;
            if entry.path.split('/').any(|part| part == GIT_DIR_NAME) {
                return Err(CheckpointError::InvalidArguments(
                    "目标快照包含禁止恢复的 .git 路径".to_owned(),
                ));
            }
            if is_excluded(exclude, &entry.path, false) {
                return Err(CheckpointError::InvalidArguments(
                    "目标快照包含被排除路径，拒绝恢复".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

fn hash_regular_files(
    runner: &GitRunner,
    workspace: &Path,
    regular: &[(usize, &str)],
    blobs: &mut [String],
    deadline: Instant,
) -> Result<(), CheckpointError> {
    if regular.is_empty() {
        return Ok(());
    }
    let mut stdin = Vec::new();
    for (_, path) in regular {
        stdin.extend_from_slice(path.as_bytes());
        stdin.push(b'\n');
    }
    let output = runner.run_text(
        &git_io::owned_args(&[
            GIT_HASH_OBJECT,
            HASH_FLAG_WRITE,
            HASH_FLAG_NO_FILTERS,
            HASH_FLAG_STDIN_PATHS,
        ]),
        Some(workspace),
        Some(&stdin),
        None,
        deadline,
    )?;
    let hashes: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    if hashes.len() != regular.len() {
        return Err(CheckpointError::Workspace(
            "hash-object 返回数量与文件数不一致".to_owned(),
        ));
    }
    for ((index, _), hash) in regular.iter().zip(hashes) {
        blobs[*index] = hash.to_owned();
    }
    Ok(())
}

fn hash_symlinks(
    runner: &GitRunner,
    workspace: &Path,
    files: &[policy::CollectedFile],
    blobs: &mut [String],
    deadline: Instant,
) -> Result<(), CheckpointError> {
    for (index, file) in files.iter().enumerate() {
        if let Some(target) = &file.symlink_target {
            blobs[index] = runner.run_text(
                &git_io::owned_args(&[GIT_HASH_OBJECT, HASH_FLAG_WRITE, HASH_FLAG_STDIN]),
                Some(workspace),
                Some(target.as_bytes()),
                None,
                deadline,
            )?;
        }
    }
    Ok(())
}

impl WorkspaceSnapshotBackend for GitShadowWorkspaceSnapshotBackend {
    fn capture(
        &self,
        workspace: &Path,
        policy: &SnapshotPolicy,
    ) -> CheckpointFuture<'_, Result<SnapshotCapture, CheckpointError>> {
        let backend = self.clone();
        let workspace = workspace.to_path_buf();
        let policy = policy.clone();
        Box::pin(async move {
            let timeout_ms = policy.operation_timeout_ms;
            let handle =
                tokio::task::spawn_blocking(move || backend.capture_blocking(&workspace, &policy));
            join_with_timeout(handle, timeout_ms).await
        })
    }

    fn diff(
        &self,
        _workspace: &Path,
        from: &SnapshotRef,
        to: &SnapshotRef,
    ) -> CheckpointFuture<'_, Result<Vec<SnapshotChange>, CheckpointError>> {
        let backend = self.clone();
        let from = from.clone();
        let to = to.clone();
        Box::pin(async move {
            let handle = tokio::task::spawn_blocking(move || backend.diff_blocking(&from, &to));
            join_with_timeout(handle, DIFF_TIMEOUT_MS).await
        })
    }

    fn restore(
        &self,
        workspace: &Path,
        target: &SnapshotRef,
        policy: &RestorePolicy,
    ) -> CheckpointFuture<'_, Result<SnapshotRestoreReport, CheckpointError>> {
        let backend = self.clone();
        let workspace = workspace.to_path_buf();
        let target = target.clone();
        let policy = policy.clone();
        Box::pin(async move {
            let timeout_ms = policy.operation_timeout_ms;
            let handle = tokio::task::spawn_blocking(move || {
                backend.restore_blocking(&workspace, &target, &policy)
            });
            join_with_timeout(handle, timeout_ms).await
        })
    }

    fn prune(&self, keep: &[SnapshotRef]) -> CheckpointFuture<'_, Result<(), CheckpointError>> {
        let backend = self.clone();
        let keep = keep.to_vec();
        Box::pin(async move {
            let handle = tokio::task::spawn_blocking(move || -> Result<(), CheckpointError> {
                let _ = keep;
                backend.ensure_repo()?;
                let _ = backend.runner().run(
                    &git_io::owned_args(&GC_ARGS),
                    None,
                    None,
                    None,
                    deadline(PRUNE_TIMEOUT_MS),
                );
                Ok(())
            });
            join_with_timeout(handle, PRUNE_TIMEOUT_MS).await
        })
    }
}

fn deadline(timeout_ms: u64) -> Instant {
    Instant::now() + Duration::from_millis(timeout_ms)
}

async fn join_with_timeout<T>(
    handle: tokio::task::JoinHandle<Result<T, CheckpointError>>,
    timeout_ms: u64,
) -> Result<T, CheckpointError> {
    match tokio::time::timeout(Duration::from_millis(timeout_ms), handle).await {
        Ok(Ok(result)) => result,
        Ok(Err(error)) => Err(CheckpointError::Workspace(format!(
            "检查点后台任务失败：{error}"
        ))),
        Err(_) => Err(CheckpointError::Timeout(timeout_ms)),
    }
}
