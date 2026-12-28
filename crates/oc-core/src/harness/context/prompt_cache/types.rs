//! Prompt Cache 请求值对象。

use crate::harness::provider::ToolDefinition;

/// 生成 prompt cache 计划所需的稳定上下文。
pub struct PromptCacheRequest<'a> {
    /// 目标模型标识。
    pub model: &'a str,
    /// 稳定系统提示词。
    pub system_prompt: &'a str,
    /// 稳定工具声明。
    pub tools: &'a [ToolDefinition],
    /// Provider/模型是否声明支持提示词缓存。
    pub supports_prompt_cache: bool,
}
