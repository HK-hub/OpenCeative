//! 工作区差异查看器状态（`/diff`）。

/// 只读工作区差异视图：仓库根、统一 diff、未跟踪文件与滚动位置。
#[derive(Debug, Clone)]
pub struct DiffView {
    /// 仓库根目录绝对路径。
    pub root: String,
    /// 相对 `HEAD` 的统一 diff 文本（可能为空）。
    pub diff: String,
    /// 未跟踪文件列表（相对仓库根）。
    pub untracked: Vec<String>,
    /// 服务端是否因输出上限截断 diff。
    pub truncated: bool,
    /// 顶部行偏移。
    pub scroll: usize,
}

impl DiffView {
    /// 新建位于顶部的差异视图。
    pub fn new(root: String, diff: String, untracked: Vec<String>, truncated: bool) -> Self {
        Self {
            root,
            diff,
            untracked,
            truncated,
            scroll: 0,
        }
    }

    /// 视图总行数上界（用于滚动钳制；含标题、空态与未跟踪标题行）。
    pub fn effective_line_count(&self) -> usize {
        let diff_lines = self.diff.lines().count();
        let untracked_lines = if self.untracked.is_empty() {
            0
        } else {
            self.untracked.len() + 2
        };
        diff_lines + untracked_lines + 3
    }
}
