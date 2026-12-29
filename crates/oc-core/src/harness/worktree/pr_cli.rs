//! GitHub CLI Pull Request 适配器：固定 argv、禁交互提示与超时。

use std::ffi::OsString;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::error::WorktreeError;
use super::ports::{WorktreeFuture, WorktreePullRequest, WorktreePullRequestProvider};

const GH_PROGRAM: &str = "gh";
const GH_TIMEOUT_MS: u64 = 60_000;
const ENV_PROMPT: &str = "GH_PROMPT_DISABLED";
const ENV_NO_COLOR: &str = "NO_COLOR";

/// 通过 `gh pr create` 创建 Pull Request。
#[derive(Debug, Default, Clone, Copy)]
pub struct GhCliPullRequestProvider;

impl GhCliPullRequestProvider {
    /// 创建适配器。
    pub fn new() -> Self {
        Self
    }
}

impl WorktreePullRequestProvider for GhCliPullRequestProvider {
    fn create(
        &self,
        request: WorktreePullRequest,
    ) -> WorktreeFuture<'_, Result<String, WorktreeError>> {
        Box::pin(async move {
            let mut command = Command::new(GH_PROGRAM);
            command
                .current_dir(&request.repo_root)
                .args([
                    OsString::from("pr"),
                    OsString::from("create"),
                    OsString::from("--head"),
                    OsString::from(&request.branch),
                    OsString::from("--base"),
                    OsString::from(&request.base_branch),
                    OsString::from("--title"),
                    OsString::from(&request.title),
                    OsString::from("--body"),
                    OsString::from(&request.body),
                ])
                .env(ENV_PROMPT, "1")
                .env(ENV_NO_COLOR, "1")
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let output =
                tokio::time::timeout(Duration::from_millis(GH_TIMEOUT_MS), command.output())
                    .await
                    .map_err(|_| {
                        WorktreeError::Git(format!("gh pr create 超时（{GH_TIMEOUT_MS}ms）"))
                    })?
                    .map_err(|error| WorktreeError::Git(format!("无法启动 gh：{error}")))?;
            if !output.status.success() {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                return Err(WorktreeError::Git(if stderr.is_empty() {
                    format!("gh pr create 退出码 {:?}", output.status.code())
                } else {
                    stderr
                }));
            }
            let stdout = String::from_utf8_lossy(&output.stdout);
            stdout
                .lines()
                .map(str::trim)
                .find(|line| line.starts_with("http://") || line.starts_with("https://"))
                .map(str::to_owned)
                .ok_or_else(|| WorktreeError::Git("gh pr create 未返回 PR URL".to_owned()))
        })
    }
}
