//! 工具共享辅助模块：参数解析、路径解析、取消检查、文本截断与搜索错误映射。

mod args;
mod cancel;
mod path;
mod search;
mod text;

pub(crate) use args::parse_arguments;
pub(crate) use cancel::check_cancelled;
pub(crate) use path::{DEFAULT_DIRECTORY, resolve_workspace_path};
pub(crate) use search::map_search_error;
pub(crate) use text::{TRUNCATED_SUFFIX, truncate_output};
