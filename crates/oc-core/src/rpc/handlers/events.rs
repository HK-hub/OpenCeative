//! 事件游标分页 RPC 处理器。

use oc_protocol::{ListEventsParams, RequestId, RpcResponse};
use serde_json::Value;

use super::super::response::{parse_params, rpc_success, store_error_response};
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
}
