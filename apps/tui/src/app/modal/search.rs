//! 转录搜索结果条目。

/// 单条转录搜索命中。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchMatch {
    /// 命中的转录条目下标。
    pub item_index: usize,
    /// 预览片段（命中条目摘要）。
    pub preview: String,
}
