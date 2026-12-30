//! 会话分叉内部计划类型（工作区准备与边界解析）。

use std::path::PathBuf;

use oc_protocol::{MessageNode, WorktreeRef};

use crate::harness::session_fork::error::ForkError;

/// 边界解析结果。
pub(super) struct BoundaryPlan {
    pub(super) prefix: Vec<MessageNode>,
    pub(super) boundary_head_message_id: Option<String>,
    pub(super) boundary_kind: &'static str,
}

/// 新 worktree 准备请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkWorkspacePlan {
    /// 源会话工作目录。
    pub source_cwd: PathBuf,
    /// 源 worktree 绑定（若存在）。
    pub source_worktree: Option<WorktreeRef>,
    /// 可选基础分支。
    pub base_branch: Option<String>,
}

/// 已准备的隔离工作区。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProvisionedWorkspace {
    /// 新 worktree 路径。
    pub path: PathBuf,
    /// 新分支名。
    pub branch: String,
    /// 基础分支。
    pub base_branch: String,
    /// 仓库根目录（补偿清理需要）。
    pub repo_root: PathBuf,
}

/// 校验分叉标题与覆盖参数。
pub(super) fn validate_boundary_tools(prefix: &[MessageNode]) -> Result<(), ForkError> {
    use std::collections::{HashMap, HashSet};

    let mut calls: HashMap<&str, usize> = HashMap::new();
    let mut results: HashMap<&str, usize> = HashMap::new();
    for message in prefix {
        match message.role {
            oc_protocol::MessageRole::Assistant => {
                for call in &message.tool_calls {
                    *calls.entry(call.id.as_str()).or_insert(0) += 1;
                }
            }
            oc_protocol::MessageRole::Tool => {
                if let Some(id) = message.tool_call_id.as_deref() {
                    *results.entry(id).or_insert(0) += 1;
                }
            }
            _ => {}
        }
    }
    let call_ids: HashSet<&str> = calls.keys().copied().collect();
    let result_ids: HashSet<&str> = results.keys().copied().collect();
    if call_ids != result_ids {
        return Err(ForkError::InvalidBoundary(
            "前缀中的 assistant tool_calls 与 tool 结果不配对".to_owned(),
        ));
    }
    if calls.values().any(|count| *count > 1) || results.values().any(|count| *count > 1) {
        return Err(ForkError::InvalidBoundary(
            "前缀中存在重复 tool_call_id 或重复工具结果".to_owned(),
        ));
    }
    Ok(())
}
