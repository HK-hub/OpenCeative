//! 环境上下文快照：工作区、平台、shell、日期与轻量 Git 元数据。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::harness::prompts::PromptVariables;
use crate::harness::settings::HarnessSettings;

const MAX_GIT_DIR_DEPTH: usize = 8;
const SHORT_HASH_CHARS: usize = 12;
const GIT_STATUS_TIMEOUT: Duration = Duration::from_millis(300);
const GIT_POLL_INTERVAL: Duration = Duration::from_millis(5);
const ENVIRONMENT_HEADER: &str = "# 当前运行环境\n";

/// 注入模型上下文的只读环境事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvironmentContext {
    /// 当前工作区路径。
    pub workspace: String,
    /// 运行平台标识。
    pub platform: String,
    /// 当前配置的终端 shell。
    pub shell: String,
    /// 当前 UTC 日期（`YYYY-MM-DD`）。
    pub date_utc: String,
    /// 检测到的 Git 分支或短提交。
    pub git_branch: Option<String>,
    /// 工作区脏状态；`None` 表示未探测或探测失败。
    pub git_dirty: Option<bool>,
}

impl EnvironmentContext {
    /// 渲染为模型可读的系统片段文本。
    pub fn render(&self) -> String {
        let git = self.git_branch.as_deref().map_or_else(
            || "未检测到 Git 仓库".to_owned(),
            |branch| format!("Git 分支/提交：{branch}"),
        );
        let dirty = match self.git_dirty {
            Some(true) => "Git 工作区：存在未提交变更",
            Some(false) => "Git 工作区：干净",
            None => "Git 工作区：未探测",
        };
        format!(
            "{ENVIRONMENT_HEADER}- 工作区：{}\n- 平台：{}\n- 终端 shell：{}\n- 当前 UTC 日期：{}\n- {git}\n- {dirty}\n",
            self.workspace, self.platform, self.shell, self.date_utc,
        )
    }
}

/// 环境上下文采集端口。
pub trait EnvironmentContextProvider: Send + Sync {
    /// 采集指定工作区的环境快照；探测失败必须降级为 `None` 而非报错。
    fn snapshot(&self, workspace: &Path, settings: &HarnessSettings) -> EnvironmentContext;
}

/// 系统实现：读取平台常量、配置与 `.git` 元数据，并对 `git status` 设置硬超时。
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemEnvironmentContextProvider;

impl SystemEnvironmentContextProvider {
    /// 创建默认环境提供者。
    pub fn new() -> Self {
        Self
    }
}

impl EnvironmentContextProvider for SystemEnvironmentContextProvider {
    fn snapshot(&self, workspace: &Path, settings: &HarnessSettings) -> EnvironmentContext {
        let git_dir = find_git_dir(workspace);
        let git_branch = git_dir.as_deref().and_then(read_branch);
        let git_dirty = git_dir.as_ref().and_then(|_| detect_dirty(workspace));
        EnvironmentContext {
            workspace: workspace.display().to_string(),
            platform: PromptVariables::detect_platform().to_owned(),
            shell: settings
                .command_shell_path
                .clone()
                .unwrap_or_else(|| settings.command_shell.as_str().to_owned()),
            date_utc: PromptVariables::today_utc(),
            git_branch,
            git_dirty,
        }
    }
}

fn read_branch(git_dir: &Path) -> Option<String> {
    let head = std::fs::read_to_string(git_dir.join("HEAD")).ok()?;
    parse_head(head.trim())
}

fn find_git_dir(workspace: &Path) -> Option<PathBuf> {
    let mut current = Some(workspace);
    for _ in 0..MAX_GIT_DIR_DEPTH {
        let directory = current?;
        let candidate = directory.join(".git");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if candidate.is_file() {
            return resolve_gitdir_file(&candidate);
        }
        current = directory.parent();
    }
    None
}

fn resolve_gitdir_file(file: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(file).ok()?;
    let target = text.trim().strip_prefix("gitdir:")?.trim();
    let path = PathBuf::from(target);
    if path.is_absolute() {
        Some(path)
    } else {
        file.parent().map(|parent| parent.join(path))
    }
}

fn parse_head(head: &str) -> Option<String> {
    if let Some(reference) = head.strip_prefix("ref:") {
        let reference = reference.trim();
        let branch = reference.strip_prefix("refs/heads/").unwrap_or(reference);
        return (!branch.is_empty()).then(|| branch.to_owned());
    }
    if head.len() >= SHORT_HASH_CHARS {
        return Some(head.chars().take(SHORT_HASH_CHARS).collect());
    }
    None
}

fn detect_dirty(workspace: &Path) -> Option<bool> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(workspace)
        .args(["status", "--porcelain", "--untracked-files=no"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + GIT_STATUS_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if !status.success() {
                    return None;
                }
                break;
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(GIT_POLL_INTERVAL),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    let output = child.wait_with_output().ok()?;
    Some(!output.stdout.is_empty())
}
