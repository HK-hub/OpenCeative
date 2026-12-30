//! 会话消息队列（Inbox）RPC 适配：参数解析与错误映射。

use oc_protocol::{
    InboxCancelParams, InboxEditParams, InboxEnqueueParams, InboxListParams, InboxReorderParams,
    InboxResumeParams, InboxSendNowParams, InboxSteerParams, JsonRpcErrorCode, RequestId,
    RpcResponse,
};
use serde_json::Value;

use crate::harness::inbox::InboxError;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_inbox_enqueue(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxEnqueueParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.enqueue(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxListParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.list(&params.session_id).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_edit(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxEditParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.edit(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_cancel(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxCancelParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.cancel(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_steer(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxSteerParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.steer(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_reorder(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxReorderParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.reorder(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_send_now(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxSendNowParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.send_now(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_inbox_resume(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: InboxResumeParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self.inbox.resume(params).await {
            Ok(result) => rpc_success(id, &result),
            Err(error) => inbox_error_response(id, error),
        }
    }
}

fn inbox_error_response(id: RequestId, error: InboxError) -> RpcResponse {
    match error {
        InboxError::Store(error) => store_error_response(id, error),
        InboxError::Unauthorized => rpc_error(
            id,
            JsonRpcErrorCode::UNAUTHORIZED,
            crate::constants::error_message::CONTROLLER_REQUIRED,
        ),
        InboxError::SessionNotFound(_) | InboxError::NotFound(_) => {
            rpc_error(id, JsonRpcErrorCode::NOT_FOUND, error.to_string())
        }
        InboxError::Conflict(_) => rpc_error(id, JsonRpcErrorCode::CONFLICT, error.to_string()),
        InboxError::InvalidArguments(_) | InboxError::Settings(_) => {
            rpc_error(id, JsonRpcErrorCode::INVALID_PARAMS, error.to_string())
        }
    }
}
