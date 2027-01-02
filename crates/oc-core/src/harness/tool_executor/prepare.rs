//! 工具执行准备阶段：注册表解析、JSON/Schema 校验与策略评估。

use std::sync::Arc;

use oc_protocol::tools;
use serde_json::Value;

use crate::harness::error::HarnessError;
use crate::harness::goal::is_goal_tool;
use crate::harness::hooks::{HookContext, ToolPayload};
use crate::harness::policy::{PolicyAction, PolicyDecision, PolicyInput};
use crate::harness::tools::{Tool, ToolOutput};

use super::constants::{
    DENIED_BY_POLICY, INVALID_ARGUMENTS_PREFIX, SCHEMA_INVALID_PREFIX, STATUS_DENIED,
    STATUS_HOOK_BLOCKED, STATUS_INVALID_ARGUMENTS, STATUS_TOOL_DISABLED, STATUS_TOOL_NOT_ALLOWED,
    STATUS_UNKNOWN_TOOL, SUBAGENT_GOAL_DENIED, TOOL_DISABLED_SUFFIX, TOOL_NOT_ALLOWED_SUFFIX,
    TOOL_SNAPSHOT_MISSING_PREFIX, UNKNOWN_TOOL_PREFIX,
};
use super::executor::DefaultToolExecutor;
use super::hook_events::hook_scope_for_request;
use super::types::{ToolBinding, ToolExecutionRecord, ToolExecutionRequest};

/// 已通过校验与策略评估、等待审批/执行的调用。
pub(super) struct PreparedCall {
    pub(super) tool: Arc<dyn Tool>,
    pub(super) arguments: Value,
    pub(super) decision: PolicyDecision,
    pub(super) hook_allow: bool,
    pub(super) hook_context: Vec<String>,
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

enum PreToolStage {
    Ready {
        arguments: Value,
        allow: bool,
        context: Vec<String>,
    },
    Rejected(CallStage),
}

impl DefaultToolExecutor {
    pub(super) async fn prepare_call(
        &self,
        request: &ToolExecutionRequest,
    ) -> Result<CallStage, HarnessError> {
        let tool = match &request.tool_binding {
            ToolBinding::Pinned(pinned) => Some(pinned.tool()),
            ToolBinding::Registry => self.deps.tools.get(&request.call.name),
            ToolBinding::Unavailable => None,
        };
        if let Some(rejection) = configuration_rejection(&request.call.name, request) {
            return self
                .reject_before_policy(
                    request,
                    rejection.status,
                    rejection.message,
                    rejection.reason,
                )
                .await;
        }
        let Some(tool) = tool else {
            let (message, reason) = match &request.tool_binding {
                ToolBinding::Unavailable => (
                    format!("{TOOL_SNAPSHOT_MISSING_PREFIX}{}", request.call.name),
                    "工具不在本步骤工具快照中",
                ),
                _ => (
                    format!("{UNKNOWN_TOOL_PREFIX}{}", request.call.name),
                    "工具未注册",
                ),
            };
            return self
                .reject_before_policy(request, STATUS_UNKNOWN_TOOL, message, reason)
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
        let (arguments, hook_allow, hook_context) =
            match self.run_pre_tool_hook(&tool, request, arguments).await? {
                PreToolStage::Ready {
                    arguments,
                    allow,
                    context,
                } => (arguments, allow, context),
                PreToolStage::Rejected(stage) => return Ok(stage),
            };
        let decision = self.evaluate_policy(&tool, &arguments, request);
        if decision.action == PolicyAction::Deny {
            super::hook_events::permission_denied(
                &self.deps.hooks,
                request,
                tool.name(),
                &arguments,
                tool.risk(),
                &decision.reason,
            )
            .await;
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
            hook_allow,
            hook_context,
        }))
    }

    async fn run_pre_tool_hook(
        &self,
        tool: &Arc<dyn Tool>,
        request: &ToolExecutionRequest,
        arguments: Value,
    ) -> Result<PreToolStage, HarnessError> {
        let scope = hook_scope_for_request(request);
        let payload = ToolPayload::new(tool.name(), arguments.clone())
            .with_call(Some(request.call.id.clone()), Some(request.call_index));
        let outcome = self
            .deps
            .hooks
            .evaluate_async(&HookContext::tool_pre(scope, payload))
            .await;
        if let Some(reason) = outcome.block_reason() {
            let stage = self
                .reject_before_policy(
                    request,
                    STATUS_HOOK_BLOCKED,
                    format!("工具被 Hook 阻断：{reason}"),
                    "Hook 阻断工具调用",
                )
                .await?;
            return Ok(PreToolStage::Rejected(stage));
        }
        let mut arguments = arguments;
        if let Some(updated) = outcome.updated_input() {
            if let Err(reason) = self
                .deps
                .validator
                .validate(&tool.parameters_schema(), updated)
            {
                let stage = self
                    .reject_before_policy(
                        request,
                        STATUS_INVALID_ARGUMENTS,
                        format!("{SCHEMA_INVALID_PREFIX}{reason}"),
                        format!("Hook 改写后的参数不符合 schema：{reason}"),
                    )
                    .await?;
                return Ok(PreToolStage::Rejected(stage));
            }
            arguments = updated.clone();
        }
        Ok(PreToolStage::Ready {
            arguments,
            allow: outcome.is_allowed(),
            context: outcome.additional_context().to_vec(),
        })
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
        )
        .with_additional_dirs(request.additional_dirs.clone())
        .with_settings(Arc::clone(&request.settings));
        self.deps.policy.evaluate(&input)
    }

    pub(super) async fn reject_before_policy(
        &self,
        _request: &ToolExecutionRequest,
        status: &str,
        message: String,
        policy_reason: impl Into<String>,
    ) -> Result<CallStage, HarnessError> {
        Ok(CallStage::Finished(ToolExecutionRecord {
            output: ToolOutput {
                content: message,
                is_error: true,
                attachments: Vec::new(),
            },
            policy: PolicyDecision::deny(policy_reason),
            approval_id: None,
            status: status.to_owned(),
            hook_context: Vec::new(),
        }))
    }
}

/// 调用期统一守卫：配置禁用、子代理目标工具与模式/画像/Skill 白名单。
///
/// 拒绝在参数校验、策略审批与执行环境解析之前完成，确保不产生任何副作用；
/// 拒绝结果作为工具错误回传模型，由模型决定换用其他工具或结束 turn。
fn configuration_rejection(
    name: &str,
    request: &ToolExecutionRequest,
) -> Option<ArgumentRejection> {
    if name == tools::ASK_USER_QUESTION && !request.settings.question.enabled {
        return Some(disabled_rejection(name, "用户提问工具已通过配置禁用"));
    }
    if is_goal_tool(name) {
        if !request.settings.goal.enabled {
            return Some(disabled_rejection(name, "会话目标子系统已通过配置禁用"));
        }
        if request.delegation_depth > 0 {
            return Some(not_allowed_rejection(name, Some(SUBAGENT_GOAL_DENIED)));
        }
    }
    if let Some(allowed) = &request.allowed_tools
        && !allowed.contains(name)
    {
        return Some(not_allowed_rejection(name, None));
    }
    None
}

fn disabled_rejection(name: &str, reason: &str) -> ArgumentRejection {
    ArgumentRejection {
        status: STATUS_TOOL_DISABLED,
        message: format!("工具 {name} {TOOL_DISABLED_SUFFIX}（{reason}）"),
        reason: reason.to_owned(),
    }
}

fn not_allowed_rejection(name: &str, reason: Option<&str>) -> ArgumentRejection {
    match reason {
        Some(reason) => ArgumentRejection {
            status: STATUS_TOOL_NOT_ALLOWED,
            message: format!("{reason}（工具 {name}）"),
            reason: reason.to_owned(),
        },
        None => ArgumentRejection {
            status: STATUS_TOOL_NOT_ALLOWED,
            message: format!("工具 {name} {TOOL_NOT_ALLOWED_SUFFIX}"),
            reason: TOOL_NOT_ALLOWED_SUFFIX.to_owned(),
        },
    }
}

fn denied_message(decision: &PolicyDecision) -> String {
    if decision.reason.trim().is_empty() {
        DENIED_BY_POLICY.to_owned()
    } else {
        format!("{DENIED_BY_POLICY}（{}）", decision.reason)
    }
}
