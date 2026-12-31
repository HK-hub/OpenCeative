//! 会话上下文压缩 RPC 处理器：授权、Hook 指引、压缩执行与成本记账。

use std::path::Path;
use std::time::Instant;

use oc_protocol::{RequestId, RpcResponse, Session, SessionCompactParams, SessionCompactResult};
use serde_json::Value;

use crate::domain::models::ModelCallKind;
use crate::harness::compaction::{
    CompactionOutcome, CompactionPolicy, CompactionReason, CompactionRequest,
};
use crate::harness::hooks::{CompactPayload, HookContext, HookEvent, HookScope};
use crate::harness::provider::{CostRecordRequest, ToolDefinition};
use crate::harness::settings::HarnessSettings;
use crate::harness::{HarnessError, ResolvedSessionScope};

use super::super::response::{
    harness_error_response, parse_params, rpc_success, store_error_response,
};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_session_compact(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params = match self.compact_params(id.clone(), params).await {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let (session, resolved) = match self.compact_target(id.clone(), &params.session_id).await {
            Ok(target) => target,
            Err(response) => return *response,
        };
        let (hook_scope, instructions) = match self
            .pre_compact_instructions(id.clone(), &session, params.instructions)
            .await
        {
            Ok(result) => result,
            Err(response) => return *response,
        };
        let tools = self.compact_tools(&resolved);
        let request =
            self.compaction_request(params.session_id, instructions, &resolved.settings, tools);
        let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
        let started = Instant::now();
        match self.harness.compaction.compact(request, cancel_rx).await {
            Ok(Some(outcome)) => {
                let latency_ms = u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX);
                let completion = ManualCompactionCompletion {
                    session: &session,
                    settings: resolved.settings.as_ref(),
                    hook_scope,
                    outcome: &outcome,
                    latency_ms,
                };
                if let Err(response) = self
                    .complete_manual_compaction(id.clone(), completion)
                    .await
                {
                    return *response;
                }
                rpc_success(id, &compact_result(outcome))
            }
            Ok(None) => rpc_success(id, &empty_compact_result()),
            Err(error) => harness_error_response(id, HarnessError::Compaction(error)),
        }
    }

    async fn compact_params(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> Result<SessionCompactParams, Box<RpcResponse>> {
        let params: SessionCompactParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return Err(response),
        };
        self.require_controller(
            id,
            &params.session_id,
            &params.client_id,
            params.lease_epoch,
        )
        .await?;
        Ok(params)
    }

    async fn compact_target(
        &self,
        id: RequestId,
        session_id: &str,
    ) -> Result<(Session, ResolvedSessionScope), Box<RpcResponse>> {
        let session = match self.repositories.sessions.get_session(session_id).await {
            Ok(Some(session)) => session,
            Ok(None) => {
                return Err(Box::new(super::super::response::rpc_error(
                    id,
                    oc_protocol::JsonRpcErrorCode::NOT_FOUND,
                    crate::constants::error_message::NOT_FOUND,
                )));
            }
            Err(error) => return Err(Box::new(store_error_response(id, error))),
        };
        let resolved = self
            .harness
            .loop_runtime
            .scope_resolver
            .resolve(&session, self.harness.current_settings())
            .await
            .map_err(|error| Box::new(harness_error_response(id, error)))?;
        Ok((session, resolved))
    }

    async fn pre_compact_instructions(
        &self,
        id: RequestId,
        session: &Session,
        instructions: Option<String>,
    ) -> Result<(HookScope, Option<String>), Box<RpcResponse>> {
        let settings = self.harness.current_settings();
        let hook_scope = HookScope::for_session(
            session,
            self.harness.provider.as_ref(),
            "",
            "",
            Path::new(&session.cwd),
            Some(&settings.default_model),
        );
        let outcome = self
            .harness
            .hooks
            .evaluate_async(&HookContext::compact_pre(
                hook_scope.clone(),
                CompactionReason::Manual.as_str(),
            ))
            .await;
        if let Some(reason) = outcome.block_reason() {
            return Err(Box::new(harness_error_response(
                id,
                HarnessError::HookBlocked {
                    event: HookEvent::PreCompact.as_str(),
                    reason: reason.to_owned(),
                },
            )));
        }
        Ok((
            hook_scope,
            merge_instructions(instructions, outcome.context_text()),
        ))
    }

    fn compact_tools(&self, resolved: &ResolvedSessionScope) -> Vec<ToolDefinition> {
        let mut tools = self.harness.tools.definitions();
        if let Some(allowed) = &resolved.allowed_tools {
            tools.retain(|definition| allowed.contains(&definition.name));
        }
        tools
    }

    async fn complete_manual_compaction(
        &self,
        id: RequestId,
        completion: ManualCompactionCompletion<'_>,
    ) -> Result<(), Box<RpcResponse>> {
        let ManualCompactionCompletion {
            session,
            settings,
            hook_scope,
            outcome,
            latency_ms,
        } = completion;
        let payload = CompactPayload {
            trigger: CompactionReason::Manual.as_str().to_owned(),
            tokens_before: Some(outcome.tokens_before),
            summary: Some(outcome.compaction.summary.clone()),
            input_tokens: Some(outcome.summary_usage.input_tokens),
            output_tokens: Some(outcome.summary_usage.output_tokens),
        };
        let _ = self
            .harness
            .hooks
            .evaluate_async(&HookContext::compact_post(hook_scope, payload))
            .await;
        let _ = self
            .harness
            .cost_recorder
            .record(CostRecordRequest {
                id: self.harness.ids.new_id(),
                project_id: session.project_id.clone(),
                session_id: session.id.clone(),
                run_id: None,
                turn_id: None,
                kind: ModelCallKind::Compaction,
                model: settings.default_model.clone(),
                usage: outcome.summary_usage,
                latency_ms,
                created_at_ms: self.harness.clock.now_ms(),
            })
            .await
            .map_err(|error| Box::new(harness_error_response(id, HarnessError::from(error))))?;
        Ok(())
    }

    fn compaction_request(
        &self,
        session_id: String,
        instructions: Option<String>,
        settings: &HarnessSettings,
        tools: Vec<ToolDefinition>,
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

struct ManualCompactionCompletion<'a> {
    session: &'a Session,
    settings: &'a HarnessSettings,
    hook_scope: HookScope,
    outcome: &'a CompactionOutcome,
    latency_ms: u64,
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
