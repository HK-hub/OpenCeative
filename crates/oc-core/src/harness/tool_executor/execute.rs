//! 执行阶段：解析执行环境、落实策略义务、调用工具并治理结果。

use std::sync::Arc;
use std::time::Instant;

use crate::harness::error::HarnessError;
use crate::harness::execution::{CancelToken, ExecutionEnvironment, ExecutionEnvironmentKind};
use crate::harness::hooks::{HookContext, HookScope, ToolPayload};
use crate::harness::policy::PolicyDecision;
use crate::harness::tools::{ToolContext, ToolError, ToolExposure, ToolOutput};
use oc_protocol::EventKind;

use super::constants::{
    EXECUTION_ENVIRONMENT_PREFIX, OBLIGATION_ENVIRONMENT_PREFIX, STATUS_ERROR,
    STATUS_EXECUTION_ENVIRONMENT_ERROR, STATUS_OK, TOOL_FAILED_PREFIX,
};
use super::events::record_event_with_status;
use super::executor::DefaultToolExecutor;
use super::hook_events::hook_scope_for_request;
use super::prepare::PreparedCall;
use super::types::{ToolExecutionRecord, ToolExecutionRequest};

/// 执行准备阶段完成后的调用参数与是否补发 `ToolCallStarted` 事件。
pub(super) struct PreparedInvocation<'a> {
    pub(super) request: &'a ToolExecutionRequest,
    pub(super) prepared: PreparedCall,
    pub(super) approval_id: Option<String>,
    pub(super) cancel: CancelToken,
    pub(super) emit_started_event: bool,
}

/// 执行环境解析结果：可用环境或 fail-closed 记录。
pub(super) enum EnvironmentStage {
    Ready(Arc<dyn ExecutionEnvironment>),
    Finished(ToolExecutionRecord),
}

impl DefaultToolExecutor {
    pub(super) async fn execute_prepared(
        &self,
        invocation: PreparedInvocation<'_>,
    ) -> Result<ToolExecutionRecord, HarnessError> {
        let PreparedInvocation {
            request,
            prepared,
            approval_id,
            cancel,
            emit_started_event,
        } = invocation;
        if *cancel.borrow() {
            return Err(HarnessError::Cancelled);
        }
        let pre_context = prepared.hook_context.clone();
        let environment = match self
            .resolve_environment(request, &prepared.decision, approval_id.clone())
            .await?
        {
            EnvironmentStage::Ready(environment) => environment,
            EnvironmentStage::Finished(mut record) => {
                record.hook_context = pre_context;
                return Ok(record);
            }
        };
        if emit_started_event {
            record_event_with_status(&self.deps, request, EventKind::ToolCallStarted, STATUS_OK)
                .await?;
        }
        let context = self.build_tool_context(request, environment, cancel)?;
        let PreparedCall {
            tool, arguments, ..
        } = prepared;
        let scope = hook_scope_for_request(request);
        let event_arguments = arguments.clone();
        let (output, mut post_context) = self
            .run_with_hooks(request, &tool, arguments, &context, scope)
            .await?;
        if !output.is_error {
            post_context.extend(
                super::hook_events::file_changed(
                    &self.deps.hooks,
                    request,
                    tool.name(),
                    &event_arguments,
                )
                .await,
            );
        }
        let mut hook_context = pre_context;
        for item in post_context {
            if !hook_context.contains(&item) {
                hook_context.push(item);
            }
        }
        let status = if output.is_error {
            STATUS_ERROR
        } else {
            STATUS_OK
        };
        Ok(ToolExecutionRecord {
            output,
            policy: prepared.decision,
            approval_id,
            status: status.to_owned(),
            hook_context,
        })
    }

    fn build_tool_context(
        &self,
        request: &ToolExecutionRequest,
        environment: Arc<dyn ExecutionEnvironment>,
        cancel: CancelToken,
    ) -> Result<ToolContext, HarnessError> {
        ToolContext::new(
            &request.cwd,
            Arc::clone(&request.settings),
            cancel,
            environment,
        )
        .map_err(|error| HarnessError::ToolSetup(error.to_string()))
        .map(|context| {
            context
                .with_session_id(request.session_id.clone())
                .with_additional_dirs(request.additional_dirs.clone())
                .with_run_context(request.run_id.clone(), request.turn_id.clone())
                .with_tool_call_id(request.call.id.clone())
                .with_controller_epoch(request.controller_epoch)
                .with_clock(Arc::clone(&self.deps.clock))
                .with_shell_resolver(Arc::clone(&self.deps.shell_resolver))
                .with_allowed_tools(request.allowed_tools.clone())
                .with_tool_catalog(Arc::clone(&self.deps.tool_catalog))
                .with_tool_activation(Arc::clone(&request.tool_activation))
                .with_delegation_depth(request.delegation_depth)
                .with_model_policy(request.current_model_policy.clone())
                .with_hooks(Arc::clone(&self.deps.hooks))
        })
    }

    async fn run_with_hooks(
        &self,
        request: &ToolExecutionRequest,
        tool: &Arc<dyn crate::harness::tools::Tool>,
        arguments: serde_json::Value,
        context: &ToolContext,
        scope: HookScope,
    ) -> Result<(ToolOutput, Vec<String>), HarnessError> {
        let started = Instant::now();
        let mut output = self
            .run_tool(request, tool, arguments.clone(), context)
            .await?;
        let duration_ms = Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX));
        let payload = ToolPayload::new(tool.name(), arguments)
            .with_call(Some(request.call.id.clone()), Some(request.call_index));
        let context = if output.is_error {
            HookContext::tool_post_failure(
                scope,
                payload.with_error(output.content.clone(), duration_ms),
            )
        } else {
            HookContext::tool_post(
                scope,
                payload.with_output(output.content.clone(), duration_ms),
            )
        };
        let outcome = self.deps.hooks.evaluate_async(&context).await;
        if !output.is_error
            && let Some(updated) = outcome.updated_output()
        {
            output.content = updated.to_owned();
        }
        // PostToolUse 阻断不回滚副作用，转为可见反馈附在工具结果后。
        if let Some(reason) = outcome.block_reason() {
            output
                .content
                .push_str(&format!("\n\n[Hook 反馈] {reason}"));
        }
        Ok((output, outcome.additional_context().to_vec()))
    }

    async fn run_tool(
        &self,
        request: &ToolExecutionRequest,
        tool: &Arc<dyn crate::harness::tools::Tool>,
        arguments: serde_json::Value,
        context: &ToolContext,
    ) -> Result<ToolOutput, HarnessError> {
        let raw_output = match tool.execute(context, arguments).await {
            Ok(output) => output,
            Err(ToolError::Cancelled) => return Err(HarnessError::Cancelled),
            Err(error) => ToolOutput {
                content: format!("{TOOL_FAILED_PREFIX}{error}"),
                is_error: true,
                attachments: Vec::new(),
            },
        };
        if tool.exposure() == ToolExposure::Deferred {
            let activated = vec![tool.name().to_owned()];
            request.tool_activation.activate(&activated);
        }
        self.deps
            .result_policy
            .apply_with_limit(
                request.session_id.clone(),
                tool.name().to_owned(),
                raw_output,
                request.settings.max_tool_output_chars,
            )
            .await
    }

    async fn resolve_environment(
        &self,
        request: &ToolExecutionRequest,
        decision: &PolicyDecision,
        approval_id: Option<String>,
    ) -> Result<EnvironmentStage, HarnessError> {
        let environment = match self.deps.executions.resolve(&request.effective_scope).await {
            Ok(environment) => environment,
            Err(error) => {
                return self
                    .environment_failure(
                        request,
                        decision,
                        approval_id,
                        format!("{EXECUTION_ENVIRONMENT_PREFIX}{error}"),
                    )
                    .await;
            }
        };
        if let Some(required) = decision.obligations.minimum_environment
            && environment.kind() != required
        {
            let message = obligation_message(required, environment.kind());
            return self
                .environment_failure(request, decision, approval_id, message)
                .await;
        }
        Ok(EnvironmentStage::Ready(environment))
    }

    async fn environment_failure(
        &self,
        _request: &ToolExecutionRequest,
        decision: &PolicyDecision,
        approval_id: Option<String>,
        message: String,
    ) -> Result<EnvironmentStage, HarnessError> {
        Ok(EnvironmentStage::Finished(ToolExecutionRecord {
            output: ToolOutput {
                content: message,
                is_error: true,
                attachments: Vec::new(),
            },
            policy: decision.clone(),
            approval_id,
            status: STATUS_EXECUTION_ENVIRONMENT_ERROR.to_owned(),
            hook_context: Vec::new(),
        }))
    }
}

fn obligation_message(
    required: ExecutionEnvironmentKind,
    current: ExecutionEnvironmentKind,
) -> String {
    format!(
        "{OBLIGATION_ENVIRONMENT_PREFIX}需要 {}，当前 {}",
        required.as_str(),
        current.as_str()
    )
}
