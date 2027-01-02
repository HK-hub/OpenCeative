//! `/btw` 侧问 RPC 处理器。

use oc_protocol::{JsonRpcErrorCode, RequestId, RpcResponse, SessionBtwParams, SessionBtwResult};
use serde_json::Value;

use super::super::response::{
    harness_error_response, parse_params, rpc_error, rpc_success, store_error_response,
};
use super::super::service::CoreService;
use crate::harness::HarnessError;
use crate::harness::side_question::{SideQuestionError, SideQuestionRequest};

impl CoreService {
    pub(in crate::rpc) async fn handle_session_btw(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: SessionBtwParams = match parse_params(id.clone(), params) {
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
        let request = SideQuestionRequest {
            session_id: params.session_id,
            question: params.question,
        };
        match self.harness.side_question.ask(request).await {
            Ok(result) => rpc_success(
                id,
                &SessionBtwResult {
                    answer: result.answer,
                },
            ),
            Err(error) => side_question_error_response(id, error),
        }
    }
}

fn side_question_error_response(id: RequestId, error: SideQuestionError) -> RpcResponse {
    match error {
        SideQuestionError::SessionNotFound => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        SideQuestionError::Disabled
        | SideQuestionError::InvalidQuestion(_)
        | SideQuestionError::EmptyAnswer => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
        SideQuestionError::Provider(error) => {
            harness_error_response(id, HarnessError::Provider(error))
        }
        SideQuestionError::Cost(error) => harness_error_response(id, HarnessError::Cost(error)),
        SideQuestionError::Store(error) => store_error_response(id, error),
        SideQuestionError::Harness(error) => harness_error_response(id, error),
        SideQuestionError::Settings(error) => {
            rpc_error(id, JsonRpcErrorCode::INTERNAL_ERROR, error.to_string())
        }
    }
}
