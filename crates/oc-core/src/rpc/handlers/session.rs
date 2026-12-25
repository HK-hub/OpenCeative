//! 会话管理、列表与上下文压缩 RPC 处理器。

use oc_protocol::{
    CreateSessionParams, RequestId, RpcResponse, SessionCompactParams, SessionCompactResult,
    SessionCreateResult, SessionIdParams, SessionListResult,
};
use serde_json::Value;

use crate::harness::HarnessError;
use crate::harness::compaction::{CompactionOutcome, CompactionPolicy, CompactionRequest};

use super::super::response::{
    harness_error_response, parse_params, rpc_success, store_error_response,
};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_session_create(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CreateSessionParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.repositories.sessions.create_session(params).await {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_get(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(session)) => rpc_success(id, &session),
            Ok(None) => super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.sessions.list_sessions().await {
            Ok(sessions) => rpc_success(id, &SessionListResult { sessions }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_compact(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionCompactParams = match parse_params(id.clone(), params) {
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
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let request = self.compaction_request(params.session_id, params.instructions);
        match self.harness.compaction.compact(request, cancel_rx).await {
            Ok(Some(outcome)) => {
                self.harness
                    .cost_recorder
                    .record(&self.harness.settings.default_model, outcome.summary_usage);
                rpc_success(id, &compact_result(outcome))
            }
            Ok(None) => rpc_success(id, &empty_compact_result()),
            Err(error) => harness_error_response(id, HarnessError::Compaction(error)),
        }
    }

    fn compaction_request(
        &self,
        session_id: String,
        instructions: Option<String>,
    ) -> CompactionRequest {
        let settings = &self.harness.settings;
        CompactionRequest {
            session_id,
            instructions,
            policy: CompactionPolicy {
                system_prompt: settings.system_prompt.clone(),
                model: settings.default_model.clone(),
                keep_recent_tokens: settings.keep_recent_tokens,
                max_input_chars: settings.max_compaction_input_chars,
                tools: self.harness.tools.definitions(),
            },
        }
    }
}

fn compact_result(outcome: CompactionOutcome) -> SessionCompactResult {
    SessionCompactResult {
        compacted: true,
        summary: outcome.compaction.summary,
        tokens_before: outcome.tokens_before,
        first_kept_message_id: outcome.compaction.first_kept_message_id,
    }
}

fn empty_compact_result() -> SessionCompactResult {
    SessionCompactResult {
        compacted: false,
        summary: String::new(),
        tokens_before: 0,
        first_kept_message_id: None,
    }
}
