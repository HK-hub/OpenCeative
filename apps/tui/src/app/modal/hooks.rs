//! Hook 配置浮层状态（`/hooks`）。

/// 单条 Hook 配置：键、当前生效值与说明。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookEntry {
    /// 配置键（`hooks.*`）。
    pub key: String,
    /// 当前作用域下的生效值（字符串化展示）。
    pub value: String,
    /// 配置说明。
    pub description: String,
}

/// Hook 配置浮层状态：条目列表与当前选中下标。
#[derive(Debug, Clone)]
pub struct HooksView {
    /// 配置条目（顺序由 Core 定义顺序决定）。
    pub entries: Vec<HookEntry>,
    /// 当前选中的条目下标。
    pub selected: usize,
}

impl HooksView {
    /// 由条目列表创建视图（选中第一条）。
    pub fn new(entries: Vec<HookEntry>) -> Self {
        Self {
            entries,
            selected: 0,
        }
    }

    /// 当前选中条目。
    pub fn current(&self) -> Option<&HookEntry> {
        self.entries.get(self.selected)
    }
}
