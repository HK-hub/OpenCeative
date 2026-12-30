//! 工作区快照路径校验、排除规则与文件收集。

use std::path::{Component, Path, PathBuf};

use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::WalkBuilder;

use crate::harness::checkpoint::error::CheckpointError;
use crate::harness::checkpoint::types::SnapshotPolicy;

use super::git_io::{GIT_DIR_NAME, TREE_MODE_FILE, TREE_MODE_SYMLINK};

const ENV_USERPROFILE: &str = "USERPROFILE";
const ENV_HOME: &str = "HOME";
const PATH_SEPARATOR: &str = "/";
const EXCLUDE_PROBE_NAME: &str = "__probe__";

/// 过滤后待写入 Git 的影子文件条目。
#[derive(Debug, Clone)]
pub(super) struct CollectedFile {
    pub(super) relative_path: String,
    pub(super) mode: String,
    pub(super) size: u64,
    pub(super) symlink_target: Option<String>,
}

/// 文件收集结果。
pub(super) struct CollectedWorkspace {
    pub(super) files: Vec<CollectedFile>,
    pub(super) skipped: u64,
}

/// 构造排除 glob 集合。
pub(super) fn build_exclude_set(patterns: &[String]) -> Result<GlobSet, CheckpointError> {
    let mut builder = GlobSetBuilder::new();
    for pattern in patterns {
        let trimmed = pattern.trim();
        if trimmed.is_empty() || trimmed != pattern || trimmed.chars().any(char::is_control) {
            return Err(CheckpointError::InvalidArguments(format!(
                "非法排除模式：{pattern}"
            )));
        }
        let glob = Glob::new(trimmed).map_err(|error| {
            CheckpointError::InvalidArguments(format!("非法排除模式 {pattern}：{error}"))
        })?;
        builder.add(glob);
    }
    builder
        .build()
        .map_err(|error| CheckpointError::InvalidArguments(format!("构建排除规则失败：{error}")))
}

/// 校验工作区路径并返回规范路径。
pub(super) fn validate_workspace(
    workspace: &Path,
    app_data_root: &Path,
) -> Result<PathBuf, CheckpointError> {
    let canonical = std::fs::canonicalize(workspace)
        .map_err(|error| CheckpointError::Workspace(format!("工作区不可访问：{error}")))?;
    if !canonical.is_dir() {
        return Err(CheckpointError::Workspace("工作区不是目录".to_owned()));
    }
    if canonical.parent().is_none() {
        return Err(CheckpointError::TooBroad(
            "不允许对文件系统根目录创建快照".to_owned(),
        ));
    }
    if let Some(home) = home_dir()
        && std::fs::canonicalize(&home).ok().as_deref() == Some(canonical.as_path())
    {
        return Err(CheckpointError::TooBroad(
            "不允许对用户 home 目录创建快照".to_owned(),
        ));
    }
    let app_data = canonicalize_maybe_missing(app_data_root);
    if app_data.starts_with(&canonical) || canonical.starts_with(&app_data) {
        return Err(CheckpointError::TooBroad(
            "工作区不能包含或位于应用数据目录".to_owned(),
        ));
    }
    Ok(canonical)
}

fn canonicalize_maybe_missing(path: &Path) -> PathBuf {
    if let Ok(canonical) = std::fs::canonicalize(path) {
        return canonical;
    }
    let mut tail = Vec::new();
    let mut cursor = path;
    while let Some(parent) = cursor.parent() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        if let Ok(mut canonical) = std::fs::canonicalize(parent) {
            for part in tail.into_iter().rev() {
                canonical.push(part);
            }
            return canonical;
        }
        cursor = parent;
    }
    path.to_path_buf()
}

/// 收集工作区快照文件；超预算返回错误，单文件超限跳过。
pub(super) fn collect_workspace(
    workspace: &Path,
    policy: &SnapshotPolicy,
) -> Result<CollectedWorkspace, CheckpointError> {
    let exclude = build_exclude_set(&policy.exclude_globs)?;
    let mut state = CollectState::new(workspace, policy);
    let walker = configured_walker(workspace, policy.include_ignored_files, exclude);
    for entry in walker {
        let Ok(entry) = entry else {
            state.skip();
            continue;
        };
        if entry.depth() == 0 {
            continue;
        }
        state.collect_entry(entry.path())?;
    }
    state
        .files
        .sort_by(|left, right| left.relative_path.cmp(&right.relative_path));
    Ok(CollectedWorkspace {
        files: state.files,
        skipped: state.skipped,
    })
}

/// 收集过程中的预算与跳过计数状态。
struct CollectState<'a> {
    workspace: &'a Path,
    policy: &'a SnapshotPolicy,
    files: Vec<CollectedFile>,
    total_bytes: u64,
    skipped: u64,
}

impl<'a> CollectState<'a> {
    fn new(workspace: &'a Path, policy: &'a SnapshotPolicy) -> Self {
        Self {
            workspace,
            policy,
            files: Vec::new(),
            total_bytes: 0,
            skipped: 0,
        }
    }

    fn skip(&mut self) {
        self.skipped = self.skipped.saturating_add(1);
    }

    fn collect_entry(&mut self, path: &Path) -> Result<(), CheckpointError> {
        let Ok(relative) = path.strip_prefix(self.workspace) else {
            return Ok(());
        };
        let Some(relative_path) = relative_path_text(relative) else {
            self.skip();
            return Ok(());
        };
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            self.skip();
            return Ok(());
        };
        if metadata.is_dir() {
            return Ok(());
        }
        if metadata.file_type().is_symlink() {
            return self.collect_symlink(path, relative_path);
        }
        if !metadata.is_file() {
            return Ok(());
        }
        let size = metadata.len();
        if size > self.policy.max_file_bytes {
            self.skip();
            return Ok(());
        }
        self.reserve(size)?;
        self.files.push(CollectedFile {
            relative_path,
            mode: file_mode(&metadata).to_owned(),
            size,
            symlink_target: None,
        });
        Ok(())
    }

    fn collect_symlink(
        &mut self,
        path: &Path,
        relative_path: String,
    ) -> Result<(), CheckpointError> {
        let Ok(target) = std::fs::read_link(path) else {
            self.skip();
            return Ok(());
        };
        let resolved = if target.is_absolute() {
            std::fs::canonicalize(&target)
        } else {
            path.parent()
                .map(|parent| std::fs::canonicalize(parent.join(&target)))
                .unwrap_or_else(|| Err(std::io::Error::other("缺少父目录")))
        };
        if !matches!(resolved, Ok(target) if target.starts_with(self.workspace)) {
            self.skip();
            return Ok(());
        }
        let target_text = target.to_string_lossy().into_owned();
        let size = target_text.len() as u64;
        if size > self.policy.max_file_bytes {
            self.skip();
            return Ok(());
        }
        self.reserve(size)?;
        self.files.push(CollectedFile {
            relative_path,
            mode: TREE_MODE_SYMLINK.to_owned(),
            size,
            symlink_target: Some(target_text),
        });
        Ok(())
    }

    fn reserve(&mut self, size: u64) -> Result<(), CheckpointError> {
        check_budget(&self.files, self.total_bytes, size, self.policy)?;
        self.total_bytes = self.total_bytes.saturating_add(size);
        Ok(())
    }
}

/// 收集工作区当前文件相对路径（用于计算恢复删除范围）。
pub(super) fn collect_restore_paths(
    workspace: &Path,
    include_ignored: bool,
    exclude_globs: &[String],
) -> Result<Vec<String>, CheckpointError> {
    let exclude = build_exclude_set(exclude_globs)?;
    let walker = configured_walker(workspace, include_ignored, exclude);
    let mut paths = Vec::new();
    for entry in walker {
        let Ok(entry) = entry else {
            continue;
        };
        if entry.depth() == 0 {
            continue;
        }
        let path = entry.path();
        let Ok(relative) = path.strip_prefix(workspace) else {
            continue;
        };
        let Some(relative_path) = relative_path_text(relative) else {
            continue;
        };
        let Ok(metadata) = std::fs::symlink_metadata(path) else {
            continue;
        };
        if metadata.is_file() || metadata.file_type().is_symlink() {
            paths.push(relative_path);
        }
    }
    Ok(paths)
}

/// 校验恢复路径安全性。
pub(super) fn validate_relative_path(path: &str) -> Result<(), CheckpointError> {
    if path.is_empty() || path.contains(['\r', '\n']) {
        return Err(CheckpointError::InvalidArguments("非法快照路径".to_owned()));
    }
    let candidate = Path::new(path);
    if candidate.is_absolute() {
        return Err(CheckpointError::InvalidArguments(
            "快照路径不能是绝对路径".to_owned(),
        ));
    }
    for component in candidate.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(CheckpointError::InvalidArguments(
                "快照路径禁止越界".to_owned(),
            ));
        }
    }
    Ok(())
}

/// 判断路径是否命中排除 glob（目录使用探针路径判断）。
pub(super) fn is_excluded(exclude: &GlobSet, relative: &str, is_dir: bool) -> bool {
    if exclude.is_match(relative) {
        return true;
    }
    if is_dir && exclude.is_match(format!("{relative}{PATH_SEPARATOR}")) {
        return true;
    }
    is_dir && exclude.is_match(format!("{relative}{PATH_SEPARATOR}{EXCLUDE_PROBE_NAME}"))
}

/// 返回用户 home 目录（平台环境变量）。
pub(super) fn home_dir() -> Option<PathBuf> {
    if cfg!(windows) {
        std::env::var_os(ENV_USERPROFILE).map(PathBuf::from)
    } else {
        std::env::var_os(ENV_HOME).map(PathBuf::from)
    }
}

fn configured_walker(workspace: &Path, include_ignored: bool, exclude: GlobSet) -> ignore::Walk {
    let root = workspace.to_path_buf();
    let filter_root = root.clone();
    let mut builder = WalkBuilder::new(&root);
    builder
        .hidden(false)
        .follow_links(false)
        .git_ignore(!include_ignored)
        .git_global(!include_ignored)
        .git_exclude(!include_ignored)
        .ignore(!include_ignored)
        .require_git(false)
        .parents(!include_ignored)
        .filter_entry(move |entry| {
            if entry.depth() == 0 {
                return true;
            }
            let Ok(relative) = entry.path().strip_prefix(&filter_root) else {
                return false;
            };
            if relative.components().any(
                |component| matches!(component, Component::Normal(name) if name == GIT_DIR_NAME),
            ) {
                return false;
            }
            let Some(text) = relative_path_text(relative) else {
                return false;
            };
            let is_dir = entry.file_type().is_some_and(|kind| kind.is_dir());
            !is_excluded(&exclude, &text, is_dir)
        });
    builder.build()
}

fn check_budget(
    files: &[CollectedFile],
    total_bytes: u64,
    size: u64,
    policy: &SnapshotPolicy,
) -> Result<(), CheckpointError> {
    if files.len().saturating_add(1) > policy.max_files {
        return Err(CheckpointError::BudgetExceeded(format!(
            "文件数超过上限 {}",
            policy.max_files
        )));
    }
    if total_bytes.saturating_add(size) > policy.max_total_bytes {
        return Err(CheckpointError::BudgetExceeded(format!(
            "总字节数超过上限 {}",
            policy.max_total_bytes
        )));
    }
    Ok(())
}

fn file_mode(metadata: &std::fs::Metadata) -> &'static str {
    #[cfg(unix)]
    {
        use super::git_io::TREE_MODE_EXEC;
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 != 0 {
            TREE_MODE_EXEC
        } else {
            TREE_MODE_FILE
        }
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        TREE_MODE_FILE
    }
}

fn relative_path_text(relative: &Path) -> Option<String> {
    let mut parts = Vec::new();
    for component in relative.components() {
        let Component::Normal(part) = component else {
            return None;
        };
        let text = part.to_str()?;
        if text.is_empty() || text.contains(['\r', '\n']) {
            return None;
        }
        parts.push(text);
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(PATH_SEPARATOR))
    }
}
