//! 工作区快照后端：路径策略、固定 argv Git 调用与隔离 Git 影子库。

mod git_io;
mod git_restore;
mod git_runner;
mod git_shadow;
mod policy;
mod restore_fs;

pub use git_shadow::{GitShadowWorkspaceSnapshotBackend, default_app_data_dir};
