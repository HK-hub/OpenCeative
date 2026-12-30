//! MCP 客户端运行设置：目录自动刷新、分页上限与资源读取上限。

use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_MCP_MAX_LIST_PAGES, DEFAULT_MCP_RESOURCE_MAX_BYTES, DEFAULT_MCP_RESTART_BASE_MS,
    DEFAULT_MCP_RESTART_MAX_MS, MAX_MCP_ELICITATION_TIMEOUT_MS, MAX_MCP_LIST_PAGES,
    MAX_MCP_RESOURCE_MAX_BYTES, MAX_MCP_RESTART_MAX_MS, MIN_MCP_ELICITATION_TIMEOUT_MS,
    MIN_MCP_RESOURCE_MAX_BYTES, MIN_MCP_RESTART_BASE_MS,
};

/// MCP 客户端可调设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpSettings {
    /// 是否订阅目录变化并自动刷新工具注册表。
    pub auto_refresh: bool,
    /// 工具/资源/模板/提示词列表的分页上限。
    pub max_list_pages: usize,
    /// 单个文本资源读取上限（字节）。
    pub resource_max_bytes: usize,
    /// Elicitation 等待用户响应超时（毫秒）。
    pub elicitation_timeout_ms: u64,
    /// MCP 会话失败后的重启退避基准（毫秒）。
    pub restart_base_ms: u64,
    /// MCP 会话重启退避上限（毫秒）。
    pub restart_max_ms: u64,
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            auto_refresh: true,
            max_list_pages: DEFAULT_MCP_MAX_LIST_PAGES,
            resource_max_bytes: DEFAULT_MCP_RESOURCE_MAX_BYTES,
            elicitation_timeout_ms: super::constants::DEFAULT_MCP_ELICITATION_TIMEOUT_MS,
            restart_base_ms: DEFAULT_MCP_RESTART_BASE_MS,
            restart_max_ms: DEFAULT_MCP_RESTART_MAX_MS,
        }
    }
}

impl McpSettings {
    /// 校验设置范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_list_pages == 0 || self.max_list_pages > MAX_MCP_LIST_PAGES {
            return Err(format!(
                "mcp.max_list_pages 必须在 1..={MAX_MCP_LIST_PAGES} 范围内"
            ));
        }
        if self.resource_max_bytes < MIN_MCP_RESOURCE_MAX_BYTES
            || self.resource_max_bytes > MAX_MCP_RESOURCE_MAX_BYTES
        {
            return Err(format!(
                "mcp.resource_max_bytes 必须在 {MIN_MCP_RESOURCE_MAX_BYTES}..={MAX_MCP_RESOURCE_MAX_BYTES} 字节范围内"
            ));
        }
        if !(MIN_MCP_ELICITATION_TIMEOUT_MS..=MAX_MCP_ELICITATION_TIMEOUT_MS)
            .contains(&self.elicitation_timeout_ms)
        {
            return Err(format!(
                "mcp.elicitation_timeout_ms 必须在 {MIN_MCP_ELICITATION_TIMEOUT_MS}..={MAX_MCP_ELICITATION_TIMEOUT_MS} 之间"
            ));
        }
        if self.restart_base_ms < MIN_MCP_RESTART_BASE_MS
            || self.restart_max_ms > MAX_MCP_RESTART_MAX_MS
            || self.restart_base_ms > self.restart_max_ms
        {
            return Err(format!(
                "mcp.restart_base_ms 必须在 {MIN_MCP_RESTART_BASE_MS}..=mcp.restart_max_ms（≤{MAX_MCP_RESTART_MAX_MS}）之间"
            ));
        }
        Ok(())
    }
}
