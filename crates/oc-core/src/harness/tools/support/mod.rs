//! 工具共享辅助模块：参数解析、路径解析、取消检查、文本截断与搜索错误映射。

mod args;
mod cancel;
mod mcp;
mod media;
mod path;
mod search;
mod shell;
mod text;
mod web;

pub(crate) use args::parse_arguments;
pub(crate) use cancel::check_cancelled;
pub(crate) use mcp::EXTERNAL_MCP_CONTENT_NOTICE;
pub(crate) use media::{MediaKind, detect_media_kind};
pub(crate) use path::{DEFAULT_DIRECTORY, resolve_workspace_path};
pub(crate) use search::map_search_error;
pub(crate) use shell::resolve_command_program;
pub(crate) use text::{TRUNCATED_SUFFIX, truncate_output};
pub(crate) use web::EXTERNAL_WEB_CONTENT_NOTICE;
