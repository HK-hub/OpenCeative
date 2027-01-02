//! 工作区差异查看器状态（`/diff`）。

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

/// 只读工作区差异视图：仓库根、staged/unstaged/untracked、分面与滚动位置。
#[derive(Debug, Clone)]
pub struct DiffView {
    /// 仓库根目录绝对路径。
    pub root: String,
    /// 已暂存统一 diff。
    pub staged: String,
    /// 未暂存统一 diff。
    pub unstaged: String,
    /// 未跟踪文件列表（相对仓库根）。
    pub untracked: Vec<String>,
    /// 服务端是否因输出上限截断任一 diff。
    pub truncated: bool,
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

    /// 新建差异视图；默认聚焦首个有内容的分面。
    pub fn new(
        root: String,
        staged: String,
        unstaged: String,
        untracked: Vec<String>,
        truncated: bool,
    ) -> Self {
        let tab = if !unstaged.is_empty() {
            DiffTab::Unstaged
        } else if !staged.is_empty() {
            DiffTab::Staged
        } else if !untracked.is_empty() {
            DiffTab::Untracked
        } else {
            DiffTab::Unstaged
        };
        Self {
            root,
            staged,
            unstaged,
            untracked,
            truncated,
            tab,
            file_index: 0,
            scroll: 0,
        }
    }

    /// 当前分面对应的统一 diff 文本；未跟踪分面返回空串。
    pub fn active_diff(&self) -> &str {
        match self.tab {
            DiffTab::Staged => &self.staged,
            DiffTab::Unstaged => &self.unstaged,
            DiffTab::Untracked => "",
        }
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
            DiffTab::Untracked => self.untracked.len(),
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
            DiffTab::Untracked => (0..self.untracked.len())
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
            .staged
            .lines()
            .count()
            .max(self.unstaged.lines().count())
            .max(self.untracked.len())
            .max(1);
        Self::CONTENT_START_LINE + content + 1
    }
}
