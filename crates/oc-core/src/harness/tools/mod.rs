//! 内置工具包：统一工具契约、注册表、工作区文件系统端口与按工具拆分的实现。
//!
//! 每个具体工具独占一个子目录（`read/`、`write/`、`grep/` 等），只依赖
//! [`Tool`] 契约与注入的 port（[`WorkspaceFs`] /
//! [`crate::harness::search::SearchBackend`] / `ExecutionEnvironment`）。
//! 新增工具必须新建独立目录并在 `registry` 注册，
//! 禁止把多个工具塞进同一个文件。

mod command;
mod contract;
mod delete;
mod edit;
mod forget;
mod fs;
mod glob;
mod grep;
mod list;
mod load_skill;
mod move_file;
mod read;
mod registry;
mod remember;
mod support;
mod todo;
mod web_fetch;
mod web_search;
mod write;

pub use command::RunCommandTool;
pub use contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput, ToolRegistry, ToolSpec,
};
pub use delete::DeleteFileTool;
pub use edit::EditFileTool;
pub use forget::ForgetTool;
pub use fs::{DirEntryInfo, PathKind, StdWorkspaceFs, WorkspaceFs};
pub use glob::GlobTool;
pub use grep::GrepTool;
pub use list::ListDirTool;
pub use load_skill::LoadSkillTool;
pub use move_file::MoveFileTool;
pub use read::ReadFileTool;
pub use registry::{BuiltinToolDeps, InMemoryToolRegistry};
pub use remember::RememberTool;
pub use todo::TodoWriteTool;
pub use web_fetch::WebFetchTool;
pub use web_search::WebSearchTool;
pub use write::WriteFileTool;
