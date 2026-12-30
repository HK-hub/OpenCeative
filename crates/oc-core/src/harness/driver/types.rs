//! Driver 请求、恢复报告与 turn 元信息值对象。

use std::path::PathBuf;

use crate::harness::model_policy::ModelExecutionPolicy;

/// Agent Loop 异步调用返回类型。
pub type AgentLoopFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// 一次 Agent Loop 请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopRequest {
    /// 目标会话。
    pub session_id: String,
    /// 用户输入。
    pub prompt: String,
    /// 本轮工具执行与工作区提示词使用的 cwd 覆盖（例如任务绑定的 worktree）。
    pub cwd_override: Option<PathBuf>,
    /// 子代理循环的模型策略；普通 turn 为 `None`。
    pub model_policy: Option<ModelExecutionPolicy>,
}

/// 由调用方预分配的 turn 标识，用于异步提交立即返回句柄。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnIdentifiers {
    /// 本次 run 标识。
    pub run_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
}

/// 崩溃恢复动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashRecoveryAction {
    /// 将未完成 run 标记为终止，避免自动重放非幂等工具。
    MarkedTerminated,
}

/// 单个被恢复的 run。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredRun {
    /// 被恢复的 run。
    pub run_id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 执行的恢复动作。
    pub action: CrashRecoveryAction,
}

/// 恢复报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    /// 本次启动恢复处理的 run 列表。
    pub recovered: Vec<RecoveredRun>,
}

/// 单次 turn 的稳定标识集合。
#[derive(Debug, Clone, Copy)]
pub struct TurnMeta<'a> {
    /// 所属会话 ID。
    pub session_id: &'a str,
    /// run ID。
    pub run_id: &'a str,
    /// turn ID。
    pub turn_id: &'a str,
}
