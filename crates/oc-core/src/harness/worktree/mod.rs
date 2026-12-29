//! Worktree 隔离（s18）：任务级 Git worktree 生命周期、注册表与端口。

mod error;
mod git_cli;
mod manager;
mod name;
mod ports;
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
    GitWorktreeChangesRequest, GitWorktreeCreate, GitWorktreeCreated, GitWorktreeRemove,
    WorktreeChanges, WorktreeFuture, WorktreeGit, WorktreeManager,
};
pub use settings::{DEFAULT_WORKTREE_ENABLED, WorktreeSettings};
pub use types::{
    CreateWorktreeRequest, KeepWorktreeRequest, RemoveWorktreeRequest, WorktreeRecord,
    WorktreeSaveOutcome, WorktreeStatus,
};
