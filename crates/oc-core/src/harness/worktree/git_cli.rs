//! Git CLI Worktree 适配器：固定 argv、禁交互提示、可配置超时。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command;

use crate::harness::settings::SettingsProvider;

use super::error::WorktreeError;
use super::ports::{
    GitWorktreeChangesRequest, GitWorktreeCreate, GitWorktreeCreated, GitWorktreeMerge,
    GitWorktreeMergeOutcome, GitWorktreeRemove, WorktreeChanges, WorktreeFuture, WorktreeGit,
};
use super::settings::DEFAULT_WORKTREE_GIT_TIMEOUT_MS;

const GIT_PROGRAM: &str = "git";
const ENV_TERMINAL_PROMPT: &str = "GIT_TERMINAL_PROMPT";
const ENV_ASKPASS: &str = "GIT_ASKPASS";
const DISABLED_ENV_VALUE: &str = "0";
const EMPTY_ENV_VALUE: &str = "";
/// 调用系统 `git` 的 Worktree 适配器；可注入运行期设置读取超时。
#[derive(Clone, Default)]
pub struct GitCliWorktree {
    settings: Option<Arc<dyn SettingsProvider>>,
}

impl GitCliWorktree {
    /// 创建 Git CLI 适配器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 注入运行期设置提供者。
    pub fn with_settings(mut self, settings: Arc<dyn SettingsProvider>) -> Self {
        self.settings = Some(settings);
        self
    }

    fn timeout_ms(&self) -> u64 {
        self.settings
            .as_ref()
            .map(|provider| provider.snapshot().worktree.git_timeout_ms)
            .unwrap_or(DEFAULT_WORKTREE_GIT_TIMEOUT_MS)
    }

    async fn run_git(&self, cwd: &Path, args: Vec<OsString>) -> Result<String, WorktreeError> {
        run_git(cwd, args, self.timeout_ms()).await
    }
}

impl WorktreeGit for GitCliWorktree {
    fn repo_root(&self, cwd: &Path) -> WorktreeFuture<'_, Result<PathBuf, WorktreeError>> {
        let cwd = cwd.to_path_buf();
        Box::pin(async move {
            let output = self
                .run_git(&cwd, vec![text("rev-parse"), text("--show-toplevel")])
                .await
                .map_err(|error| {
                    WorktreeError::NotGitRepository(format!("{}（{error}）", cwd.display()))
                })?;
            if output.is_empty() {
                return Err(WorktreeError::NotGitRepository(cwd.display().to_string()));
            }
            Ok(PathBuf::from(output))
        })
    }

    fn default_branch(&self, cwd: &Path) -> WorktreeFuture<'_, Result<String, WorktreeError>> {
        let cwd = cwd.to_path_buf();
        Box::pin(async move {
            if let Ok(reference) = self
                .run_git(
                    &cwd,
                    vec![
                        text("symbolic-ref"),
                        text("--short"),
                        text("refs/remotes/origin/HEAD"),
                    ],
                )
                .await
                && let Some(branch) = reference.strip_prefix("origin/")
            {
                return Ok(branch.to_owned());
            }
            let current = self
                .run_git(
                    &cwd,
                    vec![text("rev-parse"), text("--abbrev-ref"), text("HEAD")],
                )
                .await
                .unwrap_or_else(|_| "HEAD".to_owned());
            if current.is_empty() || current == "HEAD" {
                Ok("HEAD".to_owned())
            } else {
                Ok(current)
            }
        })
    }

    fn create(
        &self,
        request: GitWorktreeCreate,
    ) -> WorktreeFuture<'_, Result<GitWorktreeCreated, WorktreeError>> {
        Box::pin(async move {
            if let Some(parent) = request.path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    WorktreeError::Git(format!("创建 worktree 父目录失败：{error}"))
                })?;
            }
            self.run_git(
                &request.repo_root,
                vec![
                    text("worktree"),
                    text("add"),
                    text("-b"),
                    text(&request.branch),
                    request.path.as_os_str().to_os_string(),
                    text(&request.base_ref),
                ],
            )
            .await?;
            let base_commit = self
                .run_git(&request.path, vec![text("rev-parse"), text("HEAD")])
                .await
                .map_err(|error| {
                    WorktreeError::Git(format!("读取 worktree base commit 失败：{error}"))
                })?;
            Ok(GitWorktreeCreated { base_commit })
        })
    }

    fn remove(&self, request: GitWorktreeRemove) -> WorktreeFuture<'_, Result<(), WorktreeError>> {
        Box::pin(async move {
            let mut args = vec![text("worktree"), text("remove")];
            if request.force {
                args.push(text("--force"));
            }
            args.push(request.path.as_os_str().to_os_string());
            self.run_git(&request.repo_root, args).await?;
            let branch_result = self
                .run_git(
                    &request.repo_root,
                    vec![text("branch"), text("-D"), text(&request.branch)],
                )
                .await;
            if let Err(error) = branch_result {
                tracing::warn!(
                    error = %error,
                    branch = %request.branch,
                    "worktree 已移除但删除分支失败"
                );
            }
            Ok(())
        })
    }

    fn changes(
        &self,
        request: GitWorktreeChangesRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeChanges, WorktreeError>> {
        Box::pin(async move {
            let status = self
                .run_git(&request.path, vec![text("status"), text("--porcelain")])
                .await?;
            let files = u32::try_from(
                status
                    .lines()
                    .filter(|line| !line.trim().is_empty())
                    .count(),
            )
            .unwrap_or(u32::MAX);
            let range = format!("{}..HEAD", request.base_commit);
            let count = self
                .run_git(
                    &request.path,
                    vec![text("rev-list"), text("--count"), text(&range)],
                )
                .await?;
            let commits = count
                .trim()
                .parse::<u32>()
                .map_err(|_| WorktreeError::Git(format!("无法解析 worktree 提交计数：{count}")))?;
            Ok(WorktreeChanges { files, commits })
        })
    }

    fn merge_into_current(
        &self,
        request: GitWorktreeMerge,
    ) -> WorktreeFuture<'_, Result<GitWorktreeMergeOutcome, WorktreeError>> {
        Box::pin(async move {
            let range = format!("HEAD..{}", request.branch);
            let ahead = self
                .run_git(
                    &request.repo_root,
                    vec![text("rev-list"), text("--count"), text(&range)],
                )
                .await?;
            let ahead = ahead
                .trim()
                .parse::<u32>()
                .map_err(|_| WorktreeError::Git(format!("无法解析待合并提交数：{ahead}")))?;
            if ahead == 0 {
                let commit = self
                    .run_git(&request.repo_root, vec![text("rev-parse"), text("HEAD")])
                    .await
                    .ok();
                return Ok(GitWorktreeMergeOutcome {
                    merged: false,
                    commit,
                });
            }
            let merge_result = self
                .run_git(
                    &request.repo_root,
                    vec![
                        text("merge"),
                        text("--no-ff"),
                        text("--no-edit"),
                        text(&request.branch),
                    ],
                )
                .await;
            if let Err(error) = merge_result {
                let _ = self
                    .run_git(&request.repo_root, vec![text("merge"), text("--abort")])
                    .await;
                return Err(error);
            }
            let commit = self
                .run_git(&request.repo_root, vec![text("rev-parse"), text("HEAD")])
                .await
                .ok();
            Ok(GitWorktreeMergeOutcome {
                merged: true,
                commit,
            })
        })
    }
}

fn text(value: &str) -> OsString {
    OsString::from(value)
}

async fn run_git(
    cwd: &Path,
    args: Vec<OsString>,
    timeout_ms: u64,
) -> Result<String, WorktreeError> {
    let mut command = Command::new(GIT_PROGRAM);
    command
        .arg("-C")
        .arg(cwd)
        .args(&args)
        .env(ENV_TERMINAL_PROMPT, DISABLED_ENV_VALUE)
        .env(ENV_ASKPASS, EMPTY_ENV_VALUE)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms), command.output())
        .await
        .map_err(|_| WorktreeError::Git(format!("git 命令超时（{timeout_ms}ms）")))?
        .map_err(|error| WorktreeError::Git(format!("无法启动 git：{error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("退出码 {:?}", output.status.code())
        } else {
            stderr
        };
        return Err(WorktreeError::Git(detail));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
