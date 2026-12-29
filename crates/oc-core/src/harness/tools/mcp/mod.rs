//! MCP 资源/提示词工具（一工具一文件）：列表元数据默认放行，读取外部内容默认进入审批。

mod common;
mod get_prompt;
mod list_prompts;
mod list_resource_templates;
mod list_resources;
mod read_resource;

pub use common::register_mcp_resource_tools;
pub use get_prompt::GetMcpPromptTool;
pub use list_prompts::ListMcpPromptsTool;
pub use list_resource_templates::ListMcpResourceTemplatesTool;
pub use list_resources::ListMcpResourcesTool;
pub use read_resource::ReadMcpResourceTool;
