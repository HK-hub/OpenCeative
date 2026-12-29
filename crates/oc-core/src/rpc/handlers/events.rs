//! 事件游标分页 RPC 处理器。

use oc_protocol::{
    EventSubscribeParams, EventSubscribeResult, JsonRpcErrorCode, ListEventsParams, RequestId,
    RpcResponse, SessionIdParams,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_error, rpc_success, store_error_response};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_event_list(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ListEventsParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let limit = params
            .limit
            .unwrap_or(self.config.default_event_page_limit())
            .clamp(1, self.config.max_event_page_limit());
        match self
            .repositories
            .events
            .list_events(&params.session_id, params.after_seq, limit)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_event_subscribe(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: EventSubscribeParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        let session_id = SessionIdParams {
            session_id: params.session_id,
        };
        match self
            .repositories
            .sessions
            .get_session(&session_id.session_id)
            .await
        {
            Ok(Some(_)) => rpc_success(
                id,
                &EventSubscribeResult {
                    subscribed: true,
                    after_seq: params.after_seq,
                },
            ),
            Ok(None) => rpc_error(
                id,
                JsonRpcErrorCode::NOT_FOUND,
                crate::constants::error_message::NOT_FOUND,
            ),
            Err(error) => store_error_response(id, error),
        }
    }
}
