//! Worktree 端口：Git 适配器契约与领域管理器契约。

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use super::error::WorktreeError;
use super::types::{
    CreateWorktreeRequest, KeepWorktreeRequest, RemoveWorktreeRequest, WorktreeRecord,
};

/// Worktree 异步调用返回类型。
pub type WorktreeFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Git 创建 worktree 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeCreate {
    /// 仓库根目录。
    pub repo_root: PathBuf,
    /// 目标检出目录。
    pub path: PathBuf,
    /// 新建分支名。
    pub branch: String,
    /// 基础引用（提交或分支）。
    pub base_ref: String,
}

/// Git 创建 worktree 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeCreated {
    /// 创建时的基础提交 SHA。
    pub base_commit: String,
}

/// Git 移除 worktree 的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeRemove {
    /// 仓库根目录（从此目录执行 remove）。
    pub repo_root: PathBuf,
    /// 要移除的检出目录。
    pub path: PathBuf,
    /// 要删除的分支名。
    pub branch: String,
    /// 是否强制移除。
    pub force: bool,
}

/// 查询 worktree 改动状态的参数。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GitWorktreeChangesRequest {
    /// worktree 检出目录。
    pub path: PathBuf,
    /// 基础提交 SHA。
    pub base_commit: String,
}

/// worktree 未提交文件与领先提交计数。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WorktreeChanges {
    /// 未提交文件数量（含未跟踪文件）。
    pub files: u32,
    /// 领先 base commit 的提交数量。
    pub commits: u32,
}

/// Git 底层适配器端口（真实实现调用 git CLI；测试可注入 Fake）。
pub trait WorktreeGit: Send + Sync {
    /// 从给定目录发现 Git 仓库根目录。
    fn repo_root(&self, cwd: &Path) -> WorktreeFuture<'_, Result<PathBuf, WorktreeError>>;
    /// 创建 worktree 与分支并返回基础提交 SHA。
    fn create(
        &self,
        request: GitWorktreeCreate,
    ) -> WorktreeFuture<'_, Result<GitWorktreeCreated, WorktreeError>>;
    /// 移除 worktree 并删除分支。
    fn remove(&self, request: GitWorktreeRemove) -> WorktreeFuture<'_, Result<(), WorktreeError>>;
    /// 统计未提交文件与领先提交。
    fn changes(
        &self,
        request: GitWorktreeChangesRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeChanges, WorktreeError>>;
}

/// Worktree 生命周期管理器端口。
pub trait WorktreeManager: Send + Sync {
    /// 创建 worktree（可选绑定 pending 任务）。
    fn create(
        &self,
        request: CreateWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>>;
    /// 移除 worktree（受 in-progress 与脏工作区保护）。
    fn remove(
        &self,
        request: RemoveWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>>;
    /// 保留 worktree（标记 kept）。
    fn keep(
        &self,
        request: KeepWorktreeRequest,
    ) -> WorktreeFuture<'_, Result<WorktreeRecord, WorktreeError>>;
    /// 列出当前仓库根下的全部注册记录。
    fn list(&self, cwd: &Path) -> WorktreeFuture<'_, Result<Vec<WorktreeRecord>, WorktreeError>>;
}
