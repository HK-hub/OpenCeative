//! Git CLI 工作区差异适配器：固定安全参数、禁交互、可超时、可截断。

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;

use super::error::WorkspaceDiffError;
use super::path::validate_path_filter;
use super::ports::{
    WorkspaceDiffFuture, WorkspaceDiffOutput, WorkspaceDiffRequest, WorkspaceDiffer,
};

/// Git 可执行文件名（通过 PATH 解析，跨平台统一）。
const GIT_PROGRAM: &str = "git";
/// 禁用交互提示，避免无终端环境下阻塞。
const ENV_TERMINAL_PROMPT: &str = "GIT_TERMINAL_PROMPT";
/// 禁用外部 askpass 程序。
const ENV_ASKPASS: &str = "GIT_ASKPASS";
/// 禁用 Git 网络协议，保证本地只读。
const ENV_ALLOW_PROTOCOL: &str = "GIT_ALLOW_PROTOCOL";
/// 关闭布尔环境变量取值。
const ENV_FALSE: &str = "0";
/// 空环境变量取值（禁用 askpass / 协议）。
const ENV_EMPTY: &str = "";
/// 空树对象哈希：仓库尚无任何提交时作为 diff 基线，全部已跟踪文件按新增展示。
const EMPTY_TREE_HASH: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// 统一 diff 固定安全参数：禁颜色、禁外部 diff、禁 textconv、跳过子模块递归差异。
const DIFF_ARGS: [&str; 7] = [
    "diff",
    "--no-color",
    "--no-ext-diff",
    "--no-textconv",
    "--submodule=short",
    "--ignore-submodules=dirty",
    "--no-renames",
];

/// 基于系统 `git` 的工作区差异适配器。
#[derive(Debug, Clone, Copy, Default)]
pub struct GitCliWorkspaceDiffer;

impl GitCliWorkspaceDiffer {
    /// 创建 Git CLI 差异适配器。
    pub fn new() -> Self {
        Self
    }
}

impl WorkspaceDiffer for GitCliWorkspaceDiffer {
    fn diff<'a>(
        &'a self,
        request: WorkspaceDiffRequest,
    ) -> WorkspaceDiffFuture<'a, Result<WorkspaceDiffOutput, WorkspaceDiffError>> {
        Box::pin(async move { run_diff(request).await })
    }
}

/// 执行查询：探测仓库根 → 选择基线 → 取 diff 与未跟踪列表 → 按上限截断。
async fn run_diff(
    request: WorkspaceDiffRequest,
) -> Result<WorkspaceDiffOutput, WorkspaceDiffError> {
    let cwd = request.cwd.as_path();
    let root = repo_root(cwd, request.timeout_ms).await?;
    let path_filter = match request.path.as_deref() {
        Some(path) => Some(validate_path_filter(path)?),
        None => None,
    };
    let head_probe = args(&["rev-parse", "--verify", "HEAD"]);
    let base = match run_git(&root, &head_probe, request.timeout_ms).await {
        Ok(_) => "HEAD".to_owned(),
        Err(_) => EMPTY_TREE_HASH.to_owned(),
    };
    let mut staged_args: Vec<OsString> = DIFF_ARGS.iter().map(OsString::from).collect();
    staged_args.insert(1, OsString::from("--cached"));
    staged_args.push(OsString::from(base));
    if let Some(path) = &path_filter {
        staged_args.push(OsString::from("--"));
        staged_args.push(OsString::from(path));
    }
    let staged_raw = run_git(&root, &staged_args, request.timeout_ms).await?;

    let mut unstaged_args: Vec<OsString> = DIFF_ARGS.iter().map(OsString::from).collect();
    if let Some(path) = &path_filter {
        unstaged_args.push(OsString::from("--"));
        unstaged_args.push(OsString::from(path));
    }
    let unstaged_raw = run_git(&root, &unstaged_args, request.timeout_ms).await?;
    let untracked = untracked_files(&root, path_filter.as_deref(), request.timeout_ms).await?;
    let (staged, staged_truncated) = truncate_to_bytes(&staged_raw, request.max_bytes);
    let (unstaged, unstaged_truncated) = truncate_to_bytes(&unstaged_raw, request.max_bytes);
    Ok(WorkspaceDiffOutput {
        root: root.display().to_string(),
        staged,
        unstaged,
        untracked,
        truncated: staged_truncated || unstaged_truncated,
    })
}

/// 解析仓库根目录；不在仓库内时返回 [`WorkspaceDiffError::NotGitRepository`]。
async fn repo_root(cwd: &Path, timeout_ms: u64) -> Result<PathBuf, WorkspaceDiffError> {
    let root_probe = args(&["rev-parse", "--show-toplevel"]);
    let output = run_git(cwd, &root_probe, timeout_ms)
        .await
        .map_err(|_| WorkspaceDiffError::NotGitRepository(cwd.display().to_string()))?;
    let trimmed = output.trim();
    if trimmed.is_empty() {
        return Err(WorkspaceDiffError::NotGitRepository(
            cwd.display().to_string(),
        ));
    }
    Ok(PathBuf::from(trimmed))
}

/// 列出未跟踪文件（受 `.gitignore` 等排除规则约束，相对仓库根）。
async fn untracked_files(
    root: &Path,
    path_filter: Option<&str>,
    timeout_ms: u64,
) -> Result<Vec<String>, WorkspaceDiffError> {
    let mut args: Vec<OsString> = ["ls-files", "--others", "--exclude-standard"]
        .iter()
        .map(OsString::from)
        .collect();
    if let Some(path) = path_filter {
        args.push(OsString::from("--"));
        args.push(OsString::from(path));
    }
    let output = run_git(root, &args, timeout_ms).await?;
    let mut files: Vec<String> = output
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
        .collect();
    files.sort();
    Ok(files)
}

/// 按字节上限截断文本，落在 UTF-8 字符边界并返回是否截断。
fn truncate_to_bytes(text: &str, max_bytes: usize) -> (String, bool) {
    if text.len() <= max_bytes {
        return (text.to_owned(), false);
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    (text[..end].to_owned(), true)
}

/// 把字面量参数转为 `OsString` 列表，避免调用点重复构造。
fn args(values: &[&str]) -> Vec<OsString> {
    values.iter().map(OsString::from).collect()
}

/// 运行一条 git 命令；非零退出码或超时都映射为 [`WorkspaceDiffError::Git`]。
async fn run_git(
    cwd: &Path,
    args: &[OsString],
    timeout_ms: u64,
) -> Result<String, WorkspaceDiffError> {
    let mut command = Command::new(GIT_PROGRAM);
    command
        .arg("-C")
        .arg(cwd)
        .args(args)
        .env(ENV_TERMINAL_PROMPT, ENV_FALSE)
        .env(ENV_ASKPASS, ENV_EMPTY)
        .env(ENV_ALLOW_PROTOCOL, ENV_EMPTY)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let output = tokio::time::timeout(Duration::from_millis(timeout_ms), command.output())
        .await
        .map_err(|_| WorkspaceDiffError::Git(format!("git 命令超时（{timeout_ms}ms）")))?
        .map_err(|error| WorkspaceDiffError::Git(format!("无法启动 git：{error}")))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("退出码 {:?}", output.status.code())
        } else {
            stderr
        };
        return Err(WorkspaceDiffError::Git(detail));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
