//! 工作区只读查询 RPC DTO（文件搜索等客户端补全能力）。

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
