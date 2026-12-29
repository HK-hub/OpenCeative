//! Turn 启动/取消与审批响应 RPC 处理器。

use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, JsonRpcErrorCode, RequestId,
    RpcResponse, TurnCancelParams, TurnCancelResult, TurnStartParams, TurnSubmitResult,
};
use serde_json::Value;

use crate::constants::error_message;
use crate::domain::models::ApprovalResolution;
use crate::harness::HarnessError;
use crate::harness::driver::{StateMachineAgentLoop, TurnIdentifiers};

use super::super::constants::{
    APPROVAL_DECISION_ALLOW, APPROVAL_DECISION_ALLOW_ALWAYS, APPROVAL_DECISION_ALLOW_SESSION,
    APPROVAL_DECISION_DENY,
};
use super::super::response::{
    harness_error_response, parse_params, rpc_error, rpc_success, store_error_response,
};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_turn_start(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TurnStartParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let (cancel_rx, _turn_guard) = match self.harness.turns.try_start(&params.session_id) {
            Ok(started) => started,
            Err(HarnessError::ActiveTurnExists) => {
                return rpc_error(id, JsonRpcErrorCode::CONFLICT, error_message::TURN_CONFLICT);
            }
            Err(error) => return harness_error_response(id, error),
        };
        let driver = StateMachineAgentLoop::from_harness(&self.harness);
        match driver
            .run_turn_with_attachments(
                &params.session_id,
                params.prompt,
                params.attachments,
                cancel_rx,
            )
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => harness_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_turn_submit(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TurnStartParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let (cancel_rx, guard) = match self.harness.turns.try_start(&params.session_id) {
            Ok(started) => started,
            Err(HarnessError::ActiveTurnExists) => {
                return rpc_error(id, JsonRpcErrorCode::CONFLICT, error_message::TURN_CONFLICT);
            }
            Err(error) => return harness_error_response(id, error),
        };
        let identifiers = TurnIdentifiers {
            run_id: self.harness.ids.new_id(),
            turn_id: self.harness.ids.new_id(),
        };
        let result = TurnSubmitResult {
            run_id: identifiers.run_id.clone(),
            turn_id: identifiers.turn_id.clone(),
        };
        let harness = self.harness.clone();
        let session_id = params.session_id;
        drop(tokio::spawn(async move {
            let driver = StateMachineAgentLoop::from_harness(&harness);
            if let Err(error) = driver
                .run_turn_with_ids_and_attachments(
                    &session_id,
                    params.prompt,
                    params.attachments,
                    cancel_rx,
                    identifiers,
                )
                .await
            {
                tracing::debug!(
                    session_id = %session_id,
                    error = %error,
                    "异步 turn 以错误结束"
                );
            }
            drop(guard);
        }));
        rpc_success(id, &result)
    }

    pub(in crate::rpc) async fn handle_turn_cancel(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: TurnCancelParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        let cancel_requested = self.harness.turns.cancel(&params.session_id);
        rpc_success(id, &TurnCancelResult { cancel_requested })
    }

    pub(in crate::rpc) async fn handle_approval_respond(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ApprovalRespondParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        if !self
            .approvals
            .can_resolve(&params.session_id, &params.approval_id, params.lease_epoch)
        {
            return rpc_success(id, &ApprovalRespondResult { resolved: false });
        }
        let resolution = match self
            .repositories
            .approvals
            .resolve(
                &params.session_id,
                &params.approval_id,
                approval_decision_label(params.decision),
                self.harness.clock.now_ms(),
            )
            .await
        {
            Ok(resolution) => resolution,
            Err(error) => return store_error_response(id, error),
        };
        let resolved = matches!(resolution, ApprovalResolution::Resolved)
            && self.approvals.resolve(
                &params.session_id,
                &params.approval_id,
                params.lease_epoch,
                params.decision,
            );
        rpc_success(id, &ApprovalRespondResult { resolved })
    }
}

fn approval_decision_label(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Allow => APPROVAL_DECISION_ALLOW,
        ApprovalDecision::AllowSession => APPROVAL_DECISION_ALLOW_SESSION,
        ApprovalDecision::AllowAlways => APPROVAL_DECISION_ALLOW_ALWAYS,
        ApprovalDecision::Deny => APPROVAL_DECISION_DENY,
    }
}
