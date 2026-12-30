//! 会话管理、列表与上下文压缩 RPC 处理器。

use std::path::Path;
use std::time::Instant;

use oc_protocol::{
    CreateSessionParams, RequestId, RpcResponse, SessionCompactParams, SessionCompactResult,
    SessionCreateResult, SessionForkParams, SessionIdParams, SessionListResult,
    SessionSummaryResult, modes,
};
use serde_json::Value;

use crate::domain::error::StoreError;
use crate::domain::models::ModelCallKind;
use crate::harness::HarnessError;
use crate::harness::compaction::{
    CompactionOutcome, CompactionPolicy, CompactionReason, CompactionRequest,
};
use crate::harness::hooks::{HookContext, HookDecision, HookEvent, HookScope};
use crate::harness::provider::CostRecordRequest;
use crate::harness::settings::HarnessSettings;

use super::super::response::{
    harness_error_response, parse_params, rpc_error, rpc_success, store_error_response,
};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_session_create(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let mut params: CreateSessionParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let mode = params
            .mode
            .clone()
            .unwrap_or_else(|| modes::DEFAULT.to_owned());
        if !modes::is_valid(&mode) || self.harness.modes.get(&mode).is_none() {
            return super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::INVALID_PARAMS,
                format!(
                    "{}：{mode}",
                    crate::constants::error_message::UNSUPPORTED_MODE
                ),
            );
        }
        if let Some(profile) = params.agent_profile.as_deref()
            && self.harness.agents.profile(profile).is_none()
        {
            return super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::INVALID_PARAMS,
                format!(
                    "{}：{profile}",
                    crate::constants::error_message::UNSUPPORTED_AGENT_PROFILE
                ),
            );
        }
        params.mode = Some(mode);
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

    pub(in crate::rpc) async fn handle_session_fork(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionForkParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self
            .require_controller(
                id.clone(),
                &params.source_session_id,
                &params.client_id,
                params.lease_epoch,
            )
            .await
        {
            return *response;
        }
        match self
            .repositories
            .sessions
            .fork_session(
                &params.source_session_id,
                params.title,
                params.up_to_message_id,
            )
            .await
        {
            Ok(session) => rpc_success(id, &SessionCreateResult { session }),
            Err(StoreError::InvalidData(message)) => {
                rpc_error(id, oc_protocol::JsonRpcErrorCode::INVALID_PARAMS, message)
            }
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_list(&self, id: RequestId) -> RpcResponse {
        match self.repositories.sessions.list_sessions().await {
            Ok(sessions) => rpc_success(id, &SessionListResult { sessions }),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_session_summary(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionIdParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.session_summary(&params.session_id).await {
            Ok(Some(summary)) => rpc_success(id, &SessionSummaryResult { summary }),
            Ok(None) => super::super::response::rpc_error(
                id,
                oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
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
        let session = match self
            .repositories
            .sessions
            .get_session(&params.session_id)
            .await
        {
            Ok(Some(session)) => session,
            Ok(None) => {
                return super::super::response::rpc_error(
                    id,
                    oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                    crate::constants::error_message::NOT_FOUND,
                );
            }
            Err(error) => return store_error_response(id, error),
        };
        let resolved = match self
            .harness
            .loop_runtime
            .scope_resolver
            .resolve(&session, self.harness.current_settings())
            .await
        {
            Ok(resolved) => resolved,
            Err(error) => return harness_error_response(id, error),
        };
        let mut tools = self.harness.tools.definitions();
        if let Some(allowed) = &resolved.allowed_tools {
            tools.retain(|definition| allowed.contains(&definition.name));
        }
        let hook_scope = HookScope::with_cwd(&session.id, "", "", Path::new(&session.cwd));
        let instructions = match self
            .harness
            .hooks
            .evaluate_async(&HookContext::compact_pre(
                hook_scope.clone(),
                CompactionReason::Manual.as_str(),
            ))
            .await
        {
            HookDecision::Block { reason } => {
                return harness_error_response(
                    id,
                    HarnessError::HookBlocked {
                        event: HookEvent::PreCompact.as_str(),
                        reason,
                    },
                );
            }
            HookDecision::Inject { context } => {
                merge_instructions(params.instructions, Some(context))
            }
            HookDecision::Continue => params.instructions,
        };
        let request =
            self.compaction_request(params.session_id, instructions, &resolved.settings, tools);
        let started = Instant::now();
        match self.harness.compaction.compact(request, cancel_rx).await {
            Ok(Some(outcome)) => {
                let _ = self
                    .harness
                    .hooks
                    .evaluate_async(&HookContext::compact_post(
                        hook_scope,
                        CompactionReason::Manual.as_str(),
                        outcome.compaction.summary.clone(),
                    ))
                    .await;
                let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                if let Err(error) = self
                    .harness
                    .cost_recorder
                    .record(CostRecordRequest {
                        id: self.harness.ids.new_id(),
                        project_id: session.project_id,
                        session_id: session.id,
                        run_id: None,
                        turn_id: None,
                        kind: ModelCallKind::Compaction,
                        model: resolved.settings.default_model.clone(),
                        usage: outcome.summary_usage,
                        latency_ms,
                        created_at_ms: self.harness.clock.now_ms(),
                    })
                    .await
                {
                    return harness_error_response(id, HarnessError::from(error));
                }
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
        settings: &HarnessSettings,
        tools: Vec<crate::harness::provider::ToolDefinition>,
    ) -> CompactionRequest {
        CompactionRequest {
            session_id,
            reason: CompactionReason::Manual,
            instructions,
            policy: CompactionPolicy {
                system_prompt: settings.render_system_prompt(""),
                model: settings
                    .compaction_model
                    .clone()
                    .unwrap_or_else(|| settings.default_model.clone()),
                keep_recent_tokens: settings.keep_recent_tokens,
                max_input_chars: settings.max_compaction_input_chars,
                tools,
            },
        }
    }
}

fn merge_instructions(original: Option<String>, injected: Option<String>) -> Option<String> {
    match (original, injected) {
        (Some(original), Some(injected)) => {
            Some(format!("{original}\n\nHook 压缩指引：\n{injected}"))
        }
        (None, Some(injected)) => Some(injected),
        (original, None) => original,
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
