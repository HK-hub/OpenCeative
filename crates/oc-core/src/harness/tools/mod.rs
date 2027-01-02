//! 内置工具包：统一工具契约、注册表、工作区文件系统端口与按工具拆分的实现。
//!
//! 每个具体工具独占一个子目录（`read/`、`write/`、`grep/` 等），只依赖
//! [`Tool`] 契约与注入的 port（[`WorkspaceFs`] /
//! [`crate::harness::search::SearchBackend`] / `ExecutionEnvironment`）。
//! 新增工具必须新建独立目录并在 `registry` 注册，
//! 禁止把多个工具塞进同一个文件。

mod activation;
mod ask_user_question;
mod background;
mod catalog;
mod command;
mod context;
mod contract;
mod cron;
mod delete;
mod edit;
mod fs;
mod glob;
mod goal;
mod grep;
mod list;
mod load_skill;
mod mcp;
mod memory;
mod move_file;
mod read;
mod read_spill;
mod registry;
mod skill_search;
mod subagent;
pub(crate) mod support;
mod tasks;
mod team;
mod todo;
mod tool_search;
mod web;
mod worktree;
mod write;

pub use activation::{InMemoryToolActivation, ToolActivation};
pub use ask_user_question::AskUserQuestionTool;
pub use background::{
    BackgroundKillTool, BackgroundListTool, BackgroundOutputTool, BackgroundStartTool,
    BackgroundWaitTool,
};
pub use catalog::{
    PinnedTool, RegistryToolCatalog, StepToolCatalog, ToolCatalog, ToolCatalogEntry, ToolExposure,
    ToolExposurePolicy, ToolSource, filter_allowed_entries, select_visible_tools,
};
pub use command::RunCommandTool;
pub use contract::{
    Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput, ToolRegistry, ToolSpec,
};
pub use cron::{
    CronCreateTool, CronDeleteTool, CronListTool, CronPauseTool, CronResumeTool, CronUpdateTool,
};
pub use delete::DeleteFileTool;
pub use edit::EditFileTool;
pub use fs::{DirEntryInfo, PathKind, StdWorkspaceFs, WorkspaceFs};
pub use glob::GlobTool;
pub use goal::{CreateGoalTool, GetGoalTool, UpdateGoalTool};
pub use grep::GrepTool;
pub use list::ListDirTool;
pub use load_skill::LoadSkillTool;
pub use mcp::{
    GetMcpPromptTool, ListMcpPromptsTool, ListMcpResourceTemplatesTool, ListMcpResourcesTool,
    ReadMcpResourceTool, register_mcp_resource_tools,
};
pub use memory::{ForgetTool, MemorySearchTool, RememberTool};
pub use move_file::MoveFileTool;
pub use read::ReadFileTool;
pub use read_spill::ReadSpillTool;
pub use registry::{BuiltinToolDeps, InMemoryToolRegistry};
pub use skill_search::SkillSearchTool;
pub use subagent::{
    SubagentKillTool, SubagentListTool, SubagentResumeTool, SubagentTool, SubagentWaitTool,
};
pub use tasks::{
    TaskClaimTool, TaskCreateTool, TaskDeleteTool, TaskGetTool, TaskListTool, TaskUpdateTool,
};
pub use team::{
    CheckInboxTool, PlanApprovalResponseTool, SendMessageTool, ShutdownResponseTool,
    ShutdownTeammateTool, SpawnTeammateTool, SubmitPlanTool, TeamListTool,
};
pub use todo::TodoWriteTool;
pub use tool_search::{ToolSearchSettings, ToolSearchTool};
pub use web::{WebFetchTool, WebSearchTool};
pub use worktree::{
    CleanupWorktreesTool, CreateWorktreePrTool, CreateWorktreeTool, KeepWorktreeTool,
    MergeWorktreeTool, RemoveWorktreeTool,
};
pub use write::WriteFileTool;
