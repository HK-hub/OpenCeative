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
}
