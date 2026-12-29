//! 基线种子：任务级 Git worktree 管理开关。

use super::config::SeedConfig;
use crate::config_system::KEY_WORKTREE_ENABLED;

pub(super) fn seeds() -> Vec<SeedConfig> {
    SEEDS.to_vec()
}

const SEEDS: [SeedConfig; 1] = [SeedConfig {
    key: KEY_WORKTREE_ENABLED,
    category: "worktree",
    tags_json: r#"["worktree","agents","tools"]"#,
    value_type: "boolean",
    default_value_json: "true",
    description: "是否注册任务级 Git worktree 管理工具（create_worktree/remove_worktree/keep_worktree）",
    constraints_json: "{}",
    is_secret_ref: false,
}];
