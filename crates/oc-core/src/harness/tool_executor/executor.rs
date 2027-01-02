//! 默认工具执行器：编排校验、审批与执行阶段，并统一上报遥测。

use std::time::Instant;

use crate::harness::error::HarnessError;
use crate::harness::execution::CancelToken;
use crate::harness::policy::PolicyAction;
use crate::harness::telemetry::ATTR_SESSION_ID;
use crate::harness::telemetry::{SpanSpec, SpanStatus};

use super::approve::ApprovalStage;
use super::constants::TELEMETRY_TOOL_ATTR;
use super::deps::ToolExecutorDeps;
use super::execute::PreparedInvocation;
use super::ports::ToolExecutor;
use super::prepare::CallStage;
use super::types::{
    ToolEventPolicy, ToolExecutionFuture, ToolExecutionRecord, ToolExecutionRequest,
};

/// 默认工具执行器。
pub struct DefaultToolExecutor {
    pub(super) deps: ToolExecutorDeps,
}

impl DefaultToolExecutor {
    /// 使用完整依赖集合创建执行器。
    pub fn new(deps: ToolExecutorDeps) -> Self {
        Self { deps }
    }

    async fn execute_inner(
        &self,
        request: &ToolExecutionRequest,
        cancel: CancelToken,
    ) -> Result<ToolExecutionRecord, HarnessError> {
        let prepared = match self.prepare_call(request).await? {
            CallStage::Ready(prepared) => prepared,
            CallStage::Finished(record) => return Ok(record),
        };
        let approval_id = match self
            .approve_call(request, &prepared, cancel.clone())
            .await?
        {
            ApprovalStage::Authorized(id) => id,
            ApprovalStage::Finished(record) => return Ok(record),
        };
        self.execute_prepared(PreparedInvocation {
            request,
            prepared,
            approval_id,
            cancel,
            emit_started_event: request.event_policy == ToolEventPolicy::RecordStarted,
        })
        .await
    }

    async fn execute_speculative_inner(
        &self,
        request: &ToolExecutionRequest,
        cancel: CancelToken,
    ) -> Result<Option<ToolExecutionRecord>, HarnessError> {
        let prepared = match self.prepare_call(request).await? {
            CallStage::Ready(prepared) => prepared,
            CallStage::Finished(_) => return Ok(None),
        };
        if prepared.decision.action != PolicyAction::Allow {
            return Ok(None);
        }
        let record = self
            .execute_prepared(PreparedInvocation {
                request,
                prepared,
                approval_id: None,
                cancel,
                emit_started_event: false,
            })
            .await?;
        Ok(Some(record))
    }
}

impl ToolExecutor for DefaultToolExecutor {
    fn execute(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<ToolExecutionRecord, HarnessError>> {
        Box::pin(async move {
            let tool_name = request.call.name.clone();
            let span = self.deps.telemetry.span(
                SpanSpec::new("tool.execute")
                    .with_attribute(TELEMETRY_TOOL_ATTR, tool_name.clone())
                    .with_attribute(ATTR_SESSION_ID, request.session_id.clone()),
            );
            let started = Instant::now();
            let result = self.execute_inner(&request, cancel).await;
            let latency_ms = started.elapsed().as_secs_f64() * 1_000.0;
            self.deps.telemetry.histogram_ms(
                "tool.latency_ms",
                latency_ms,
                &[(TELEMETRY_TOOL_ATTR, tool_name.as_str())],
            );
            self.deps.telemetry.counter(
                "tool.calls",
                1,
                &[(TELEMETRY_TOOL_ATTR, tool_name.as_str())],
            );
            match &result {
                Ok(record) => span.finish(if record.output.is_error {
                    SpanStatus::Error("tool_error".to_owned())
                } else {
                    SpanStatus::Ok
                }),
                Err(error) => {
                    span.finish(SpanStatus::Error(error.failure_code().to_owned()));
                }
            }
            result
        })
    }

    fn execute_speculative(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<Option<ToolExecutionRecord>, HarnessError>> {
        Box::pin(async move {
            let tool_name = request.call.name.clone();
            let span = self.deps.telemetry.span(
                SpanSpec::new("tool.execute.speculative")
                    .with_attribute(TELEMETRY_TOOL_ATTR, tool_name.clone())
                    .with_attribute(ATTR_SESSION_ID, request.session_id.clone()),
            );
            let started = Instant::now();
            let result = self.execute_speculative_inner(&request, cancel).await;
            let latency_ms = started.elapsed().as_secs_f64() * 1_000.0;
            self.deps.telemetry.histogram_ms(
                "tool.latency_ms",
                latency_ms,
                &[(TELEMETRY_TOOL_ATTR, tool_name.as_str())],
            );
            match &result {
                Ok(Some(record)) => {
                    self.deps.telemetry.counter(
                        "tool.calls",
                        1,
                        &[(TELEMETRY_TOOL_ATTR, tool_name.as_str())],
                    );
                    span.finish(if record.output.is_error {
                        SpanStatus::Error("tool_error".to_owned())
                    } else {
                        SpanStatus::Ok
                    });
                }
                Ok(None) => span.finish(SpanStatus::Ok),
                Err(error) => span.finish(SpanStatus::Error(error.failure_code().to_owned())),
            }
            result
        })
    }
}
