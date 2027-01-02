//! 工作区只读查询的稳定枚举值。

/// 授权目录不是 Git 仓库，因而不纳入多仓库差异快照。
pub const DIFF_SKIP_NOT_GIT_REPOSITORY: &str = "not_git_repository";
/// 授权目录的 Git 差异查询失败，保留在跳过列表中供 UI 提示。
pub const DIFF_SKIP_GIT_ERROR: &str = "git_error";
