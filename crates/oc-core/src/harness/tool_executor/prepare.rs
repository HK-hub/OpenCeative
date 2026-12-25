//! 工具执行准备阶段：注册表解析、JSON/Schema 校验与策略评估。

use std::sync::Arc;

use serde_json::Value;

use crate::harness::error::HarnessError;
use crate::harness::policy::{PolicyAction, PolicyDecision, PolicyInput};
use crate::harness::tools::{Tool, ToolOutput};

use super::constants::{
    DENIED_BY_POLICY, INVALID_ARGUMENTS_PREFIX, SCHEMA_INVALID_PREFIX, STATUS_DENIED,
    STATUS_INVALID_ARGUMENTS, STATUS_UNKNOWN_TOOL, UNKNOWN_TOOL_PREFIX,
};
use super::events::record_completed;
use super::executor::DefaultToolExecutor;
use super::types::{ToolExecutionRecord, ToolExecutionRequest};

/// 已通过校验与策略评估、等待审批/执行的调用。
pub(super) struct PreparedCall {
    pub(super) tool: Arc<dyn Tool>,
    pub(super) arguments: Value,
    pub(super) decision: PolicyDecision,
}

/// 准备阶段结果：可继续执行或提前结束。
pub(super) enum CallStage {
    Ready(PreparedCall),
    Finished(ToolExecutionRecord),
}

struct ArgumentRejection {
    status: &'static str,
    message: String,
    reason: String,
}

impl DefaultToolExecutor {
    pub(super) async fn prepare_call(
        &self,
        request: &ToolExecutionRequest,
    ) -> Result<CallStage, HarnessError> {
        let Some(tool) = self.deps.tools.get(&request.call.name) else {
            return self
                .reject_before_policy(
                    request,
                    STATUS_UNKNOWN_TOOL,
                    format!("{UNKNOWN_TOOL_PREFIX}{}", request.call.name),
                    "工具未注册",
                )
                .await;
        };
        let arguments = match self.check_arguments(&tool, request) {
            Ok(arguments) => arguments,
            Err(rejection) => {
                return self
                    .reject_before_policy(
                        request,
                        rejection.status,
                        rejection.message,
                        rejection.reason,
                    )
                    .await;
            }
        };
        let decision = self.evaluate_policy(&tool, &arguments, request);
        if decision.action == PolicyAction::Deny {
            return self
                .reject_before_policy(
                    request,
                    STATUS_DENIED,
                    denied_message(&decision),
                    decision.reason.clone(),
                )
                .await;
        }
        Ok(CallStage::Ready(PreparedCall {
            tool,
            arguments,
            decision,
        }))
    }

    fn check_arguments(
        &self,
        tool: &Arc<dyn Tool>,
        request: &ToolExecutionRequest,
    ) -> Result<Value, ArgumentRejection> {
        let arguments: Value =
            serde_json::from_str(&request.call.arguments).map_err(|error| ArgumentRejection {
                status: STATUS_INVALID_ARGUMENTS,
                message: format!("{INVALID_ARGUMENTS_PREFIX}{error}"),
                reason: "工具参数不是合法 JSON".to_owned(),
            })?;
        self.deps
            .validator
            .validate(&tool.parameters_schema(), &arguments)
            .map_err(|reason| ArgumentRejection {
                status: STATUS_INVALID_ARGUMENTS,
                message: format!("{SCHEMA_INVALID_PREFIX}{reason}"),
                reason: format!("schema 校验失败：{reason}"),
            })?;
        Ok(arguments)
    }

    fn evaluate_policy(
        &self,
        tool: &Arc<dyn Tool>,
        arguments: &Value,
        request: &ToolExecutionRequest,
    ) -> PolicyDecision {
        let input = PolicyInput::new(
            tool.name(),
            tool.risk(),
            arguments.clone(),
            request.cwd.clone(),
            request.policy_scope.clone(),
        );
        self.deps.policy.evaluate(&input)
    }

    async fn reject_before_policy(
        &self,
        request: &ToolExecutionRequest,
        status: &str,
        message: String,
        policy_reason: impl Into<String>,
    ) -> Result<CallStage, HarnessError> {
        record_completed(&self.deps, request, status).await?;
        Ok(CallStage::Finished(ToolExecutionRecord {
            output: ToolOutput {
                content: message,
                is_error: true,
            },
            policy: PolicyDecision::deny(policy_reason),
            approval_id: None,
            status: status.to_owned(),
        }))
    }
}

fn denied_message(decision: &PolicyDecision) -> String {
    if decision.reason.trim().is_empty() {
        DENIED_BY_POLICY.to_owned()
    } else {
        format!("{DENIED_BY_POLICY}（{}）", decision.reason)
    }
}
