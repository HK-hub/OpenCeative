//! 事件触发规则管理 RPC。

use oc_protocol::{
    EventTriggerCreateParams, EventTriggerCreateResult, EventTriggerDeleteParams,
    EventTriggerDeleteResult, EventTriggerDto, EventTriggerListParams, EventTriggerListResult,
    JsonRpcErrorCode, RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::event_trigger::{EventTrigger, EventTriggerCreateRequest, EventTriggerError};

impl CoreService {
    pub(in crate::rpc) async fn handle_event_trigger_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: EventTriggerListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.harness.event_triggers.list(&params.session_id).await {
            Ok(triggers) => rpc_success(
                id,
                &EventTriggerListResult {
                    triggers: triggers.iter().map(trigger_dto).collect(),
                },
            ),
            Err(error) => error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_event_trigger_create(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: EventTriggerCreateParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let request = EventTriggerCreateRequest {
            session_id: params.session_id,
            name: params.name,
            event_name: params.event_name,
            prompt: params.prompt,
            cooldown_ms: params.cooldown_ms,
            enabled: params.enabled,
        };
        match self.harness.event_triggers.create(request).await {
            Ok(trigger) => rpc_success(
                id,
                &EventTriggerCreateResult {
                    trigger: trigger_dto(&trigger),
                },
            ),
            Err(error) => error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_event_trigger_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: EventTriggerDeleteParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .harness
            .event_triggers
            .delete(&params.session_id, &params.trigger_id)
            .await
        {
            Ok(deleted) => rpc_success(id, &EventTriggerDeleteResult { deleted }),
            Err(error) => error_response(id, error),
        }
    }
}

fn trigger_dto(trigger: &EventTrigger) -> EventTriggerDto {
    EventTriggerDto {
        id: trigger.id.clone(),
        session_id: trigger.session_id.clone(),
        name: trigger.name.clone(),
        event_name: trigger.event_name.clone(),
        prompt: trigger.prompt.clone(),
        cooldown_ms: trigger.cooldown_ms,
        enabled: trigger.enabled,
        last_fired_at_ms: trigger.last_fired_at_ms,
        created_at_ms: trigger.created_at_ms,
        updated_at_ms: trigger.updated_at_ms,
    }
}

fn error_response(id: RequestId, error: EventTriggerError) -> RpcResponse {
    match error {
        EventTriggerError::SessionNotFound(_) | EventTriggerError::NotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        EventTriggerError::InvalidRequest(_) | EventTriggerError::TooManyTriggers(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        EventTriggerError::Store(_) => {
            tracing::warn!(error = %error, "事件触发 RPC 存储失败");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}
