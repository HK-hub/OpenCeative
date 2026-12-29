//! Worktree 名称校验：只允许单段安全 slug，防止目录逃逸。

use super::error::WorktreeError;

/// worktree 名称最大字符数。
pub const MAX_WORKTREE_NAME_CHARS: usize = 64;

/// 校验 worktree 名称：`[A-Za-z0-9._-]{1,64}` 且拒绝 `.`/`..`。
pub fn validate_worktree_name(name: &str) -> Result<(), WorktreeError> {
    if name.is_empty() || name.chars().count() > MAX_WORKTREE_NAME_CHARS {
        return Err(WorktreeError::InvalidName(format!(
            "长度必须在 1..={MAX_WORKTREE_NAME_CHARS} 之间：{name:?}"
        )));
    }
    if name == "." || name == ".." {
        return Err(WorktreeError::InvalidName(format!(
            "不能使用 . 或 ..：{name}"
        )));
    }
    if !name
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-'))
    {
        return Err(WorktreeError::InvalidName(format!(
            "只允许字母、数字、点、下划线和短横线：{name}"
        )));
    }
    Ok(())
}
