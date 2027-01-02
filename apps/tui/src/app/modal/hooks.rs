//! Hook 配置只读视图条目（`/hooks`）。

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
