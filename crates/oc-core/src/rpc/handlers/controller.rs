//! Session controller 租约 RPC 处理器。

use oc_protocol::{
    ControllerClaimParams, ControllerReleaseParams, ControllerTransferParams, RequestId,
    RpcResponse,
};
use serde_json::Value;

use super::super::response::{parse_params, rpc_success, store_error_response};
use super::super::service::CoreService;

impl CoreService {
    pub(in crate::rpc) async fn handle_controller_claim(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ControllerClaimParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .controllers
            .claim_controller(&params.session_id, &params.client_id)
            .await
        {
            Ok(result) => {
                if result.leased
                    && let Err(error) = self.inbox.on_controller_claimed(&params.session_id).await
                {
                    tracing::warn!(error = %error, session_id = %params.session_id, "controller claim 后唤醒 Inbox 失败");
                }
                rpc_success(id, &result)
            }
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_controller_release(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ControllerReleaseParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .controllers
            .release_controller(&params.session_id, &params.client_id, params.lease_epoch)
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }

    pub(in crate::rpc) async fn handle_controller_transfer(
        &self,
        id: RequestId,
        params: Option<Value>,
    ) -> RpcResponse {
        let params: ControllerTransferParams = match parse_params(id.clone(), params) {
            Ok(params) => params,
            Err(response) => return *response,
        };
        match self
            .repositories
            .controllers
            .transfer_controller(
                &params.session_id,
                &params.from_client_id,
                &params.to_client_id,
                params.lease_epoch,
            )
            .await
        {
            Ok(result) => rpc_success(id, &result),
            Err(error) => store_error_response(id, error),
        }
    }
}
