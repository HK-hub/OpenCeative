//! 用户提问列表与回答 RPC。

use oc_protocol::{
    JsonRpcErrorCode, QuestionListParams, QuestionListResult, QuestionRespondParams,
    QuestionRespondResult, RequestId, RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;
use crate::constants::error_message;
use crate::harness::question::{QuestionError, QuestionResolveOutcome};

impl CoreService {
    pub(in crate::rpc) async fn handle_question_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: QuestionListParams = match parse_params(id.clone(), params) {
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
        match self.harness.questions.list(&params.session_id).await {
            Ok(questions) => rpc_success(id, &QuestionListResult { questions }),
            Err(QuestionError::Store(_)) => {
                tracing::error!(session_id = %params.session_id, "读取待回答问题失败");
                rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                )
            }
            Err(error) => rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string()),
        }
    }

    pub(in crate::rpc) async fn handle_question_respond(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: QuestionRespondParams = match parse_params(id.clone(), params) {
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
            .questions
            .resolve(
                &params.session_id,
                &params.question_id,
                params.lease_epoch,
                &params.answers,
                params.supplement.as_deref(),
            )
            .await
        {
            Ok(QuestionResolveOutcome::ResolvedRecovered { session_id }) => {
                self.harness.spawn_resume_turn(session_id);
                rpc_success(id, &QuestionRespondResult { resolved: true })
            }
            Ok(outcome) => rpc_success(
                id,
                &QuestionRespondResult {
                    resolved: outcome.is_resolved(),
                },
            ),
            Err(QuestionError::InvalidAnswers(reason)) => {
                rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, reason)
            }
            Err(error @ QuestionError::Store(_)) => {
                tracing::error!(error = %error, "提交用户问题答案失败");
                rpc_error(
                    id,
                    JsonRpcErrorCode::INTERNAL_ERROR,
                    error_message::INTERNAL_ERROR,
                )
            }
            Err(error) => rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string()),
        }
    }
}
