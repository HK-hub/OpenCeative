//! MCP 客户端运行设置：目录自动刷新、分页上限与资源读取上限。

use serde::{Deserialize, Serialize};

use super::constants::{
    DEFAULT_MCP_MAX_LIST_PAGES, DEFAULT_MCP_RESOURCE_MAX_BYTES, MAX_MCP_LIST_PAGES,
    MAX_MCP_RESOURCE_MAX_BYTES, MIN_MCP_RESOURCE_MAX_BYTES,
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
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            auto_refresh: true,
            max_list_pages: DEFAULT_MCP_MAX_LIST_PAGES,
            resource_max_bytes: DEFAULT_MCP_RESOURCE_MAX_BYTES,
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
        Ok(())
    }
}
