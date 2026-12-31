//! 工具执行器与结果治理端口。

use crate::harness::error::HarnessError;
use crate::harness::execution::CancelToken;
use crate::harness::tools::ToolOutput;

use super::types::{ToolExecutionFuture, ToolExecutionRecord, ToolExecutionRequest};

/// 工具执行器端口。
pub trait ToolExecutor: Send + Sync {
    /// 执行单个工具调用并完成事件/遥测记录。
    fn execute(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<ToolExecutionRecord, HarnessError>>;

    /// 流式阶段推测执行：仅对策略为 `Allow` 的并发安全只读工具提前执行，
    /// 不写持久事件；不满足条件或无需推测时返回 `Ok(None)`。
    ///
    /// 调用方必须在响应结算（RequestFinish 通过）后按原票据顺序落库并补发
    /// `ToolCallStarted` 事件；重试/阻断/取消时丢弃结果，不得重复产生副作用。
    fn execute_speculative(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<Option<ToolExecutionRecord>, HarnessError>> {
        let _ = (request, cancel);
        Box::pin(async { Ok(None) })
    }
}

/// 工具结果治理端口（截断与溢出存储）。
pub trait ToolResultPolicy: Send + Sync {
    /// 应用输出上限与溢出策略。
    fn apply(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>>;

    /// 使用调用方给定的输出上限（通常来自本 turn 会话作用域设置快照）。
    ///
    /// 默认实现忽略上限并委托 [`Self::apply`]，便于自定义策略保持既有行为；
    /// `DefaultToolResultPolicy` 覆写为按给定上限截断与写溢出。
    fn apply_with_limit(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
        _max_chars: usize,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>> {
        self.apply(session_id, tool_name, output)
    }
}
