//! Hook 端口：可插拔的 pre/post 工具钩子。

use super::types::{HookContext, HookDecision};

/// 钩子实现；实现必须快速返回、不做阻塞 IO（需要命令钩子时放独立适配器）。
pub trait Hook: Send + Sync {
    /// 钩子名称（诊断与日志用）。
    fn name(&self) -> &'static str;
    /// 事件回调。
    fn on_event(&self, context: &HookContext) -> HookDecision;
}
