//! 多仓库工作区差异查看器状态（`/diff`）。

use oc_protocol::{WorkspaceGitDiffResult, WorkspaceRepositoryDiff, WorkspaceRepositoryDiffSkip};

/// 差异分面。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiffTab {
    /// 已暂存改动。
    Staged,
    /// 未暂存改动。
    #[default]
    Unstaged,
    /// 未跟踪文件。
    Untracked,
}

impl DiffTab {
    /// 全部分面（固定展示顺序）。
    pub const ALL: [Self; 3] = [Self::Staged, Self::Unstaged, Self::Untracked];

    /// 下一个分面（循环）。
    pub const fn next(self) -> Self {
        match self {
            Self::Staged => Self::Unstaged,
            Self::Unstaged => Self::Untracked,
            Self::Untracked => Self::Staged,
        }
    }

    /// 上一个分面（循环）。
    pub const fn previous(self) -> Self {
        match self {
            Self::Staged => Self::Untracked,
            Self::Unstaged => Self::Staged,
            Self::Untracked => Self::Unstaged,
        }
    }
}

/// 只读多仓库差异视图：仓库 tabs、staged/unstaged/untracked 分面、文件与滚动位置。
#[derive(Debug, Clone)]
pub struct DiffView {
    /// 去重后的仓库差异快照。
    pub repositories: Vec<WorkspaceRepositoryDiff>,
    /// 未纳入结果的授权目录。
    pub skipped: Vec<WorkspaceRepositoryDiffSkip>,
    /// 当前仓库下标。
    pub repo_index: usize,
    /// 当前分面。
    pub tab: DiffTab,
    /// 当前分面内选中的文件下标。
    pub file_index: usize,
    /// 顶部行偏移。
    pub scroll: usize,
}

impl DiffView {
    /// UI 使用的固定头部行数：仓库根、分面栏、截断提示/空行、分隔空行。
    pub const CONTENT_START_LINE: usize = 4;

    /// 新建差异视图；默认聚焦主仓库首个有内容的分面。
    pub fn new(result: WorkspaceGitDiffResult) -> Self {
        let tab = result
            .repositories
            .first()
            .map_or(DiffTab::Unstaged, preferred_tab);
        Self {
            repositories: result.repositories,
            skipped: result.skipped,
            repo_index: 0,
            tab,
            file_index: 0,
            scroll: 0,
        }
    }

    /// 当前仓库；空列表时为 `None`。
    pub fn active_repo(&self) -> Option<&WorkspaceRepositoryDiff> {
        self.repositories.get(self.repo_index)
    }

    /// 当前仓库根目录（空列表时返回空串）。
    pub fn root(&self) -> &str {
        self.active_repo()
            .map_or("", |repository| repository.root.as_str())
    }

    /// 当前仓库是否被截断。
    pub fn truncated(&self) -> bool {
        self.active_repo()
            .is_some_and(|repository| repository.truncated)
    }

    /// 当前仓库的未跟踪文件列表。
    pub fn untracked(&self) -> &[String] {
        self.active_repo()
            .map_or(&[], |repository| repository.untracked.as_slice())
    }

    /// 当前分面对应的统一 diff 文本；未跟踪分面或空列表返回空串。
    pub fn active_diff(&self) -> &str {
        let Some(repository) = self.active_repo() else {
            return "";
        };
        match self.tab {
            DiffTab::Staged => &repository.staged,
            DiffTab::Unstaged => &repository.unstaged,
            DiffTab::Untracked => "",
        }
    }

    /// 切换到指定仓库并重置分面、文件与滚动位置。
    pub fn select_repo(&mut self, index: usize) {
        if self.repositories.is_empty() {
            return;
        }
        self.repo_index = index.min(self.repositories.len() - 1);
        self.file_index = 0;
        self.scroll = 0;
        self.tab = preferred_tab(&self.repositories[self.repo_index]);
    }

    /// 在仓库间前后切换（循环）。
    pub fn jump_repo(&mut self, delta: isize) {
        let count = self.repositories.len();
        if count <= 1 {
            return;
        }
        let next = (self.repo_index as isize + delta).rem_euclid(count as isize) as usize;
        self.select_repo(next);
    }

    /// 切换分面并重置滚动与文件选择。
    pub fn select_tab(&mut self, tab: DiffTab) {
        self.tab = tab;
        self.file_index = 0;
        self.scroll = 0;
    }

    /// 当前分面的文件数。
    pub fn file_count(&self) -> usize {
        match self.tab {
            DiffTab::Staged | DiffTab::Unstaged => self
                .active_diff()
                .lines()
                .filter(|line| line.starts_with("diff --git "))
                .count(),
            DiffTab::Untracked => self.untracked().len(),
        }
    }

    /// 每个文件标题在查看器中的绝对行偏移。
    pub fn file_offsets(&self) -> Vec<usize> {
        match self.tab {
            DiffTab::Staged | DiffTab::Unstaged => self
                .active_diff()
                .lines()
                .enumerate()
                .filter(|(_, line)| line.starts_with("diff --git "))
                .map(|(line, _)| Self::CONTENT_START_LINE + line)
                .collect(),
            DiffTab::Untracked => (0..self.untracked().len())
                .map(|index| Self::CONTENT_START_LINE + index)
                .collect(),
        }
    }

    /// 在文件间前后跳转，并把滚动位置对齐到文件标题。
    pub fn jump_file(&mut self, delta: isize) {
        let offsets = self.file_offsets();
        if offsets.is_empty() {
            return;
        }
        let last = offsets.len().saturating_sub(1);
        let current = self.file_index.min(last) as isize + delta;
        self.file_index = current.clamp(0, last as isize) as usize;
        self.scroll = offsets[self.file_index];
    }

    /// 视图总行数上界（用于滚动钳制；含固定头部与底部提示行）。
    pub fn effective_line_count(&self) -> usize {
        let content = self
            .active_diff()
            .lines()
            .count()
            .max(self.untracked().len())
            .max(1);
        Self::CONTENT_START_LINE + content + 1
    }
}

/// 默认聚焦首个有内容的分面。
fn preferred_tab(repository: &WorkspaceRepositoryDiff) -> DiffTab {
    if !repository.unstaged.is_empty() {
        DiffTab::Unstaged
    } else if !repository.staged.is_empty() {
        DiffTab::Staged
    } else if !repository.untracked.is_empty() {
        DiffTab::Untracked
    } else {
        DiffTab::Unstaged
    }
}
