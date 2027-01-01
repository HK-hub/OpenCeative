//! 目录类数据缓存：提示词模板、长期记忆、事件触发与 MCP elicitation。
//!
//! 这些数据由 Core 的只读 RPC 拉取并缓存；状态栏计数与目录面板
//! 都以本结构为唯一数据源，避免各 UI 组件重复请求。
//! 工具清单不缓存：它由当前会话的模式能力包直接推导，避免与 `mode.list` 漂移。

use oc_protocol::{EventTriggerDto, McpElicitationDto, MemoryEntryDto, PromptTemplateDescriptor};

/// 目录数据缓存。
#[derive(Debug, Clone, Default)]
pub struct CatalogData {
    /// 内置系统提示词模板。
    pub prompts: Vec<PromptTemplateDescriptor>,
    /// 长期记忆条目。
    pub memories: Vec<MemoryEntryDto>,
    /// 当前会话事件触发规则。
    pub triggers: Vec<EventTriggerDto>,
    /// 挂起中的 MCP elicitation 请求。
    pub elicitations: Vec<McpElicitationDto>,
}

impl CatalogData {
    /// 启用中的事件触发规则数。
    pub fn enabled_triggers(&self) -> usize {
        self.triggers
            .iter()
            .filter(|trigger| trigger.enabled)
            .count()
    }
}
