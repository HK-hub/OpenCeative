//! Worktree 隔离（s18）：任务级 Git worktree 生命周期、注册表与端口。

mod error;
mod git_cli;
mod manager;
mod manager_cleanup;
mod name;
mod ports;
mod pr_cli;
mod settings;
mod types;

pub use error::WorktreeError;
pub use git_cli::GitCliWorktree;
pub use manager::{
    DEFAULT_WORKTREE_BASE_REF, DefaultWorktreeManager, WORKTREE_BRANCH_PREFIX, WORKTREE_STATE_DIR,
    WORKTREE_SUBDIR,
};
pub use name::{MAX_WORKTREE_NAME_CHARS, validate_worktree_name};
pub use ports::{
    GitWorktreeChangesRequest, GitWorktreeCreate, GitWorktreeCreated, GitWorktreeMerge,
    GitWorktreeMergeOutcome, GitWorktreeRemove, WorktreeChanges, WorktreeFuture, WorktreeGit,
    WorktreeManager, WorktreePullRequest, WorktreePullRequestProvider,
};
pub use pr_cli::GhCliPullRequestProvider;
pub use settings::{
    DEFAULT_WORKTREE_ENABLED, DEFAULT_WORKTREE_GH_TIMEOUT_MS, DEFAULT_WORKTREE_GIT_TIMEOUT_MS,
    MAX_WORKTREE_GH_TIMEOUT_MS, MAX_WORKTREE_GIT_TIMEOUT_MS, MIN_WORKTREE_GH_TIMEOUT_MS,
    MIN_WORKTREE_GIT_TIMEOUT_MS, WorktreeSettings,
};
pub use types::{
    CleanupWorktreesOutcome, CleanupWorktreesRequest, CreateWorktreePrRequest,
    CreateWorktreeRequest, KeepWorktreeRequest, MergeWorktreeOutcome, MergeWorktreeRequest,
    RemoveWorktreeRequest, WorktreePrOutcome, WorktreeRecord, WorktreeSaveOutcome, WorktreeStatus,
};
