//! Worktree 白盒测试：名称校验边界。

use crate::harness::worktree::{MAX_WORKTREE_NAME_CHARS, WorktreeError, validate_worktree_name};

#[test]
fn valid_worktree_names_pass() {
    for name in ["auth-fix", "ui_login", "v1.2.3", "A", "a1._-"] {
        assert!(validate_worktree_name(name).is_ok(), "应允许：{name}");
    }
    let max = "a".repeat(MAX_WORKTREE_NAME_CHARS);
    assert!(validate_worktree_name(&max).is_ok());
}

#[test]
fn invalid_worktree_names_are_rejected() {
    let too_long = "a".repeat(MAX_WORKTREE_NAME_CHARS + 1);
    for name in [
        "",
        ".",
        "..",
        "../escape",
        "a/b",
        "a\\b",
        "name with space",
        "name\0",
        "名字",
        "a*",
        too_long.as_str(),
    ] {
        let error = validate_worktree_name(name).expect_err("应拒绝非法名称");
        assert!(
            matches!(error, WorktreeError::InvalidName(_)),
            "错误类型应为 InvalidName：{error}"
        );
    }
}
