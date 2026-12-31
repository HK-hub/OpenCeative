//! 工具执行器 Hook 事件辅助：权限拒绝与工具驱动文件变更。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, tools};
use serde_json::Value;

use crate::harness::hooks::{
    FileChangedPayload, HookContext, HookRegistry, HookScope, PermissionPayload,
};
use crate::harness::policy::risk_label;

use super::types::ToolExecutionRequest;

pub(super) fn hook_scope_for_request(request: &ToolExecutionRequest) -> HookScope {
    let scope = HookScope::with_cwd(
        &request.session_id,
        &request.run_id,
        &request.turn_id,
        &request.cwd,
    );
    let scope = match &request.policy_scope.mode {
        Some(mode) => scope.with_mode(mode.clone()),
        None => scope,
    };
    let scope = match &request.policy_scope.agent_profile {
        Some(profile) => scope.with_agent_profile(profile.clone()),
        None => scope,
    };
    let scope = match &request.current_model_policy {
        Some(policy) => scope.with_model(policy.model.clone()),
        None => scope,
    };
    let scope = match request.provider.as_deref().filter(|name| !name.is_empty()) {
        Some(provider) => scope.with_provider(provider),
        None => scope,
    };
    match request
        .protocol
        .as_deref()
        .filter(|protocol| !protocol.is_empty())
    {
        Some(protocol) => scope.with_protocol(protocol),
        None => scope,
    }
}

/// 派发权限拒绝观察事件。
pub(super) async fn permission_denied(
    hooks: &Arc<HookRegistry>,
    request: &ToolExecutionRequest,
    tool_name: &str,
    arguments: &Value,
    risk: ApprovalRisk,
    reason: &str,
) {
    let payload = PermissionPayload {
        tool_name: tool_name.to_owned(),
        tool_input: arguments.clone(),
        tool_use_id: Some(request.call.id.clone()),
        risk: risk_label(risk).to_owned(),
        summary: reason.to_owned(),
        decision: Some("deny".to_owned()),
        reason: Some(reason.to_owned()),
    };
    let _ = hooks
        .evaluate_async(&HookContext::permission_denied(
            hook_scope_for_request(request),
            payload,
        ))
        .await;
}

/// 文件工具成功后的 `FileChanged` 观察事件；返回附加上下文。
pub(super) async fn file_changed(
    hooks: &Arc<HookRegistry>,
    request: &ToolExecutionRequest,
    tool_name: &str,
    arguments: &Value,
) -> Vec<String> {
    let Some(payload) = file_changed_payload(tool_name, arguments, request) else {
        return Vec::new();
    };
    let outcome = hooks
        .evaluate_async(&HookContext::file_changed(
            hook_scope_for_request(request),
            payload,
        ))
        .await;
    outcome.additional_context().to_vec()
}

fn file_changed_payload(
    tool_name: &str,
    arguments: &Value,
    request: &ToolExecutionRequest,
) -> Option<FileChangedPayload> {
    let (path, previous_path, operation) = match tool_name {
        tools::WRITE_FILE => (arguments.get("path")?.as_str()?.to_owned(), None, "write"),
        tools::EDIT_FILE => (arguments.get("path")?.as_str()?.to_owned(), None, "edit"),
        tools::DELETE_FILE => (arguments.get("path")?.as_str()?.to_owned(), None, "delete"),
        tools::MOVE_FILE => (
            arguments.get("to")?.as_str()?.to_owned(),
            Some(arguments.get("from")?.as_str()?.to_owned()),
            "move",
        ),
        _ => return None,
    };
    Some(FileChangedPayload {
        path,
        previous_path,
        operation: operation.to_owned(),
        tool: tool_name.to_owned(),
        tool_use_id: Some(request.call.id.clone()),
    })
}
