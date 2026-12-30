//! 会话目标工具：`get_goal` / `create_goal` / `update_goal`。
//!
//! 目标工具只对顶层会话可见可调用；子代理会话在可见性过滤阶段被隐藏，
//! 执行阶段由 [`ensure_top_level`] 再次拒绝，形成纵深防御。

mod create;
mod get;
mod update;

pub use create::CreateGoalTool;
pub use get::GetGoalTool;
pub use update::UpdateGoalTool;

use super::contract::{ToolContext, ToolOutput};

const SUBAGENT_DENIED: &str = "子代理会话不支持目标管理";

pub(super) fn ensure_top_level(context: &ToolContext) -> Result<(), ToolOutput> {
    if context.delegation_depth > 0 {
        Err(ToolOutput::error(SUBAGENT_DENIED))
    } else {
        Ok(())
    }
}
