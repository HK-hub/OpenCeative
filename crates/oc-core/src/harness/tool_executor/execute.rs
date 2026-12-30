//! 执行阶段：解析执行环境、落实策略义务、调用工具并治理结果。

use crate::harness::error::HarnessError;
use crate::harness::execution::{CancelToken, ExecutionEnvironment, ExecutionEnvironmentKind};
use crate::harness::hooks::{HookContext, HookDecision, HookScope};
use crate::harness::policy::PolicyDecision;
use crate::harness::tools::{ToolContext, ToolError, ToolExposure, ToolOutput};
use oc_protocol::EventKind;
use std::sync::Arc;

use super::constants::{
    EXECUTION_ENVIRONMENT_PREFIX, OBLIGATION_ENVIRONMENT_PREFIX, STATUS_ERROR,
    STATUS_EXECUTION_ENVIRONMENT_ERROR, STATUS_OK, TOOL_FAILED_PREFIX,
};
use super::events::record_event_with_status;
use super::executor::DefaultToolExecutor;
use super::prepare::PreparedCall;
use super::types::{ToolExecutionRecord, ToolExecutionRequest};

/// 执行环境解析结果：可用环境或 fail-closed 记录。
pub(super) enum EnvironmentStage {
    Ready(Arc<dyn ExecutionEnvironment>),
    Finished(ToolExecutionRecord),
}

impl DefaultToolExecutor {
    pub(super) async fn execute_prepared(
        &self,
        request: &ToolExecutionRequest,
        prepared: PreparedCall,
        approval_id: Option<String>,
        cancel: CancelToken,
    ) -> Result<ToolExecutionRecord, HarnessError> {
        if *cancel.borrow() {
            return Err(HarnessError::Cancelled);
        }
        let environment = match self
            .resolve_environment(request, &prepared.decision, approval_id.clone())
            .await?
        {
            EnvironmentStage::Ready(environment) => environment,
            EnvironmentStage::Finished(record) => return Ok(record),
        };
        record_event_with_status(&self.deps, request, EventKind::ToolCallStarted, STATUS_OK)
            .await?;
        let context = self.build_tool_context(request, environment, cancel)?;
        let PreparedCall {
            tool, arguments, ..
        } = prepared;
        let scope = HookScope::with_cwd(
            &request.session_id,
            &request.run_id,
            &request.turn_id,
            &request.cwd,
        );
        let output = self
            .run_with_hooks(request, &tool, arguments, &context, scope)
            .await?;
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
        })
    }

    async fn run_with_hooks(
        &self,
        request: &ToolExecutionRequest,
        tool: &Arc<dyn crate::harness::tools::Tool>,
        arguments: serde_json::Value,
        context: &ToolContext,
        scope: HookScope,
    ) -> Result<ToolOutput, HarnessError> {
        let tool_name = tool.name().to_owned();
        let pre = HookContext::tool_pre(scope.clone(), tool_name.clone(), arguments.clone());
        let output = match self.deps.hooks.evaluate_async(&pre).await {
            HookDecision::Block { reason } => {
                ToolOutput::error(format!("工具被 Hook 阻断：{reason}"))
            }
            HookDecision::Continue | HookDecision::Inject { .. } => {
                self.run_tool(request, tool, arguments.clone(), context)
                    .await?
            }
        };
        let post = HookContext::tool_post(scope, tool_name, arguments, output.content.clone());
        // PostToolUse 仅用于观察：返回 Block 也不会回滚已发生的副作用。
        let _ = self.deps.hooks.evaluate_async(&post).await;
        Ok(output)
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
            },
            policy: decision.clone(),
            approval_id,
            status: STATUS_EXECUTION_ENVIRONMENT_ERROR.to_owned(),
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
