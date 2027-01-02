//! 审批列表与权限解释 RPC。

use oc_protocol::{
    ApprovalListParams, ApprovalListResult, ApprovalRequest, ApprovalRisk, JsonRpcErrorCode,
    PermissionExplainParams, PermissionExplainResult, RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::policy::{PolicyInput, PolicyScope};

impl CoreService {
    pub(in crate::rpc) async fn handle_approval_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ApprovalListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND);
            }
            Err(error) => return store_error_response(id, error),
        }
        match self
            .repositories
            .approvals
            .list_pending(&params.session_id)
            .await
        {
            Ok(records) => {
                let approvals = records
                    .into_iter()
                    .map(|record| ApprovalRequest {
                        id: record.id,
                        tool_call_id: record.tool_call_id,
                        risk: parse_risk(&record.risk),
                        summary: record.summary,
                        expires_at_ms: record.expires_at_ms,
                        decision: None,
                    })
                    .collect();
                rpc_success(id, &ApprovalListResult { approvals })
            }
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_permission_explain(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: PermissionExplainParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let session = match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => {
                return rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error_message::NOT_FOUND);
            }
            Err(error) => return store_error_response(id, error),
        };
        let Some(tool) = self.harness.tools.get(&params.tool_name) else {
            return rpc_error(
                id,
                JsonRpcErrorCode::INVALID_PARAMS,
                format!("未知工具：{}", params.tool_name),
            );
        };
        let risk = tool.risk();
        let input = PolicyInput::new(
            params.tool_name,
            risk,
            params.arguments,
            session.cwd.clone(),
            PolicyScope {
                project_id: Some(session.project_id.clone()),
                mode: Some(session.mode.clone()),
                agent_profile: session.agent_profile.clone(),
                session_id: Some(session.id.clone()),
            },
        )
        .with_additional_dirs(
            session
                .additional_dirs
                .iter()
                .map(std::path::PathBuf::from)
                .collect(),
        );
        let decision = self.harness.policy.evaluate(&input);
        rpc_success(
            id,
            &PermissionExplainResult {
                action: action_label(decision.action).to_owned(),
                reason: decision.reason,
                matched_rule: decision.matched_rule,
                risk,
            },
        )
    }
}

fn parse_risk(raw: &str) -> ApprovalRisk {
    match raw {
        "低" | "low" => ApprovalRisk::Low,
        "中" | "medium" => ApprovalRisk::Medium,
        _ => ApprovalRisk::High,
    }
}

fn action_label(action: crate::harness::policy::PolicyAction) -> &'static str {
    match action {
        crate::harness::policy::PolicyAction::Allow => "allow",
        crate::harness::policy::PolicyAction::Ask => "ask",
        crate::harness::policy::PolicyAction::Deny => "deny",
    }
}
