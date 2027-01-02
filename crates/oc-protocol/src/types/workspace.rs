//! 工作区只读查询 RPC DTO（文件搜索、Git 差异查看等客户端能力）。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 工作区文件搜索参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSearchParams {
    /// 目标会话标识（使用其会话工作目录，含 worktree 覆盖）。
    pub session_id: String,
    /// 查询字符串（为空时返回按路径排序的文件列表）。
    pub query: String,
    /// 最大返回条数；省略时使用默认值，超过上限按上限截断。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 单个工作区文件匹配项。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceFileMatch {
    /// 相对会话工作目录的路径（始终使用 `/` 分隔）。
    pub path: String,
    /// 文件名。
    pub name: String,
    /// 匹配得分（越大越优先）。
    pub score: u32,
}

/// 工作区文件搜索结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceSearchResult {
    /// 按得分降序、路径升序排列的匹配文件。
    pub files: Vec<WorkspaceFileMatch>,
}

/// `workspace.git_diff` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceGitDiffParams {
    /// 目标会话标识（使用其会话工作目录，含 worktree 覆盖）。
    pub session_id: String,
    /// 可选的路径过滤（相对会话工作目录的路径，不允许绝对路径或 `..` 逃逸）。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// 单个仓库的只读 Git 差异快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceRepositoryDiff {
    /// 仓库根目录绝对路径（`git rev-parse --show-toplevel` 的结果）。
    pub root: String,
    /// 已暂存改动（index 相对 `HEAD` 或空树）的统一 diff 文本；无改动时为空字符串。
    pub staged: String,
    /// 未暂存改动（工作区相对 index）的统一 diff 文本；无改动时为空字符串。
    pub unstaged: String,
    /// 未跟踪文件列表（相对仓库根，`/` 分隔，按路径升序）。
    pub untracked: Vec<String>,
    /// `staged` 或 `unstaged` 是否因超过服务端字节上限被截断。
    pub truncated: bool,
}

/// 未能纳入多仓库差异结果的授权目录。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceRepositoryDiffSkip {
    /// 被跳过的授权目录路径。
    pub path: String,
    /// 稳定原因码：`not_git_repository` 或 `git_error`。
    pub reason: String,
}

/// 工作区 Git 差异查询结果。
///
/// `repositories` 以会话主工作目录所在仓库优先，其余按 `additional_dirs`
/// 授权顺序排列并去重；`skipped` 记录非 Git 或查询失败的附加目录，
/// 避免静默丢失授权目录的差异状态。每个仓库的 `staged` / `unstaged`
/// 分别在服务端截断到字节上限，客户端不得假设完整。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct WorkspaceGitDiffResult {
    /// 去重后的仓库差异快照（可能为空）。
    pub repositories: Vec<WorkspaceRepositoryDiff>,
    /// 被跳过的授权目录及稳定原因码。
    pub skipped: Vec<WorkspaceRepositoryDiffSkip>,
}
