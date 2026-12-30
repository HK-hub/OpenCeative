//! Turn 启动/取消与审批响应 RPC 处理器。

use oc_protocol::{
    ApprovalDecision, ApprovalRespondParams, ApprovalRespondResult, JsonRpcErrorCode, RequestId,
    RpcResponse, TurnCancelParams, TurnCancelResult, TurnStartParams, TurnSubmitResult,
};
use serde_json::Value;

use crate::constants::error_message;
use crate::domain::models::ApprovalResolution;
use crate::harness::driver::{StateMachineAgentLoop, TurnGuard, TurnIdentifiers};
use crate::harness::{Harness, HarnessError};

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
        let submitted = SubmittedTurn {
            harness: self.harness.clone(),
            params,
            cancel_rx,
            identifiers,
            guard,
        };
        drop(tokio::spawn(async move { submitted.run().await }));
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
        if !cancel_requested
            && let Err(error) = self.inbox.pause_after_user_stop(&params.session_id).await
        {
            tracing::warn!(error = %error, session_id = %params.session_id, "空闲会话 Stop 暂停 Inbox 失败");
        }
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

struct SubmittedTurn {
    harness: Harness,
    params: TurnStartParams,
    cancel_rx: tokio::sync::watch::Receiver<bool>,
    identifiers: TurnIdentifiers,
    guard: TurnGuard,
}

impl SubmittedTurn {
    async fn run(self) {
        let driver = StateMachineAgentLoop::from_harness(&self.harness);
        let result = driver
            .run_turn_with_ids_and_attachments(
                &self.params.session_id,
                self.params.prompt,
                self.params.attachments,
                self.cancel_rx,
                self.identifiers,
            )
            .await;
        if let Err(error) = result {
            tracing::debug!(
                session_id = %self.params.session_id,
                error = %error,
                "异步 turn 以错误结束"
            );
        }
        drop(self.guard);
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
