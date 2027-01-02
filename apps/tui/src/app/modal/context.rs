//! 上下文统计视图状态（`/context`）。

use oc_protocol::SessionSummary;

/// 上下文与统计视图：只展示服务端真实返回的数据。
#[derive(Debug, Clone)]
pub struct ContextView {
    /// 会话摘要投影（turn/工具/压缩/子代理计数）。
    pub summary: SessionSummary,
    /// 配置中心解析出的上下文窗口 token 上限（`harness.context_window_tokens`）。
    pub configured_window: Option<u64>,
}
