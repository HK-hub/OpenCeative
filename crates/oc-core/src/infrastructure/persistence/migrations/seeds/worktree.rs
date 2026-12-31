//! 基线种子：任务级 Git worktree 管理开关。

use super::config::SeedConfig;
use crate::config_system::{
    KEY_WORKTREE_ENABLED, KEY_WORKTREE_GH_TIMEOUT_MS, KEY_WORKTREE_GIT_TIMEOUT_MS,
};

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 3] = [
    SeedConfig {
        key: KEY_WORKTREE_ENABLED,
        category: "worktree",
        tags_json: r#"["worktree","agents","tools"]"#,
        value_type: "boolean",
        default_value_json: "true",
        description: "是否注册任务级 Git worktree 管理工具（create_worktree/remove_worktree/keep_worktree）",
        constraints_json: "{}",
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_WORKTREE_GIT_TIMEOUT_MS,
        category: "worktree",
        tags_json: r#"["worktree","git","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "60000",
        description: "Worktree Git 命令超时时间（1000..=600000 毫秒）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
    SeedConfig {
        key: KEY_WORKTREE_GH_TIMEOUT_MS,
        category: "worktree",
        tags_json: r#"["worktree","gh","timeout"]"#,
        value_type: "duration_ms",
        default_value_json: "60000",
        description: "Worktree GitHub CLI 超时时间（1000..=600000 毫秒）",
        constraints_json: r#"{"min":1000,"max":600000}"#,
        is_secret_ref: false,
    },
];
