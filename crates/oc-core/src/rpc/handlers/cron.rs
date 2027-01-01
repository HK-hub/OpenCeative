//! Cron 定时任务管理 RPC。

use oc_protocol::{
    CronControlParams, CronDeleteParams, CronDeleteResult, CronListParams, CronListResult,
    CronRunNowParams, CronRunNowResult, CronScheduleDto, CronScheduleResult, CronUpdateParams,
    CronUpdateResult, JsonRpcErrorCode, RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::cron::{CronError, CronSchedule, CronUpdateRequest};

impl CoreService {
    pub(in crate::rpc) async fn handle_cron_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CronListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self.require_session(id.clone(), &params.session_id).await {
            return *response;
        }
        match self.harness.cron.list(&params.session_id).await {
            Ok(schedules) => rpc_success(
                id,
                &CronListResult {
                    schedules: schedules.iter().map(schedule_dto).collect(),
                },
            ),
            Err(error) => cron_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_cron_delete(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CronDeleteParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self.require_session(id.clone(), &params.session_id).await {
            return *response;
        }
        match self
            .harness
            .cron
            .delete(&params.session_id, &params.schedule_id)
            .await
        {
            Ok(deleted) => rpc_success(id, &CronDeleteResult { deleted }),
            Err(error) => cron_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_cron_run_now(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CronRunNowParams = match parse_params(id.clone(), params) {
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
        match self
            .harness
            .cron
            .run_now(&params.session_id, &params.schedule_id)
            .await
        {
            Ok(outcome) => rpc_success(
                id,
                &CronRunNowResult {
                    status: outcome.status.as_str().to_owned(),
                    turn_id: outcome.turn_id,
                    run_id: outcome.run_id,
                    error: outcome.error,
                },
            ),
            Err(error) => cron_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_cron_pause(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        self.handle_cron_control(id, params, false).await
    }

    pub(in crate::rpc) async fn handle_cron_resume(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        self.handle_cron_control(id, params, true).await
    }

    pub(in crate::rpc) async fn handle_cron_update(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: CronUpdateParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self.require_session(id.clone(), &params.session_id).await {
            return *response;
        }
        match self
            .harness
            .cron
            .update(CronUpdateRequest {
                session_id: params.session_id,
                schedule_id: params.schedule_id,
                cron: params.cron,
                prompt: params.prompt,
                recurring: params.recurring,
                timezone: params.timezone,
                name: params.name,
            })
            .await
        {
            Ok(schedule) => rpc_success(
                id,
                &CronUpdateResult {
                    schedule: schedule_dto(&schedule),
                },
            ),
            Err(error) => cron_error_response(id, error),
        }
    }

    async fn handle_cron_control(
        &self,
        id: RequestId,
        params: Option<Value>,
        resume: bool,
    ) -> RpcResponse {
        let params: CronControlParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        if let Err(response) = self.require_session(id.clone(), &params.session_id).await {
            return *response;
        }
        let result = if resume {
            self.harness
                .cron
                .resume(&params.session_id, &params.schedule_id)
                .await
        } else {
            self.harness
                .cron
                .pause(&params.session_id, &params.schedule_id)
                .await
        };
        match result {
            Ok(schedule) => rpc_success(
                id,
                &CronScheduleResult {
                    schedule: schedule_dto(&schedule),
                },
            ),
            Err(error) => cron_error_response(id, error),
        }
    }

    async fn require_session(
        &self,
        id: RequestId,
        session_id: &str,
    ) -> Result<(), Box<RpcResponse>> {
        match self.repositories.sessions.get_session(session_id).await {
            Ok(Some(_)) => Ok(()),
            Ok(None) => Err(Box::new(rpc_error(
                id,
                JsonRpcErrorCode::NOT_FOUND,
                error_message::NOT_FOUND,
            ))),
            Err(error) => Err(Box::new(store_error_response(id, error))),
        }
    }
}

fn schedule_dto(schedule: &CronSchedule) -> CronScheduleDto {
    CronScheduleDto {
        id: schedule.id.clone(),
        session_id: schedule.session_id.clone(),
        name: schedule.name.clone(),
        cron_expression: schedule.cron_expression.clone(),
        timezone: schedule.timezone.clone(),
        prompt: schedule.prompt.clone(),
        recurring: schedule.recurring,
        status: schedule.status.as_str().to_owned(),
        next_run_at_ms: schedule.next_run_at_ms,
        expires_at_ms: schedule.expires_at_ms,
        last_run_at_ms: schedule.last_run_at_ms,
        last_outcome: schedule.last_outcome.map(|value| value.as_str().to_owned()),
        last_error: schedule.last_error.clone(),
        run_count: schedule.run_count,
        created_at_ms: schedule.created_at_ms,
        updated_at_ms: schedule.updated_at_ms,
    }
}

fn cron_error_response(id: RequestId, error: CronError) -> RpcResponse {
    match error {
        CronError::SessionNotFound(_) | CronError::NotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        CronError::Disabled
        | CronError::InvalidCron(_)
        | CronError::InvalidTimezone(_)
        | CronError::InvalidPrompt(_)
        | CronError::InvalidName(_)
        | CronError::InvalidState(_)
        | CronError::TooManySchedules(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        CronError::Store(_) | CronError::Internal(_) => {
            tracing::warn!(error = %error, "Cron RPC 失败");
            rpc_error(
                id,
                JsonRpcErrorCode::INTERNAL_ERROR,
                error_message::INTERNAL_ERROR,
            )
        }
    }
}
