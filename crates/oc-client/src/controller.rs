//! 会话 controller 租约封装：申请、冲突识别、显式接管与释放。

use oc_protocol::{
    ControllerClaimParams, ControllerClaimResult, ControllerMutationResult,
    ControllerReleaseParams, ControllerTransferParams, SessionController, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

/// 确保 controller 租约后的状态。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ControllerStatus {
    /// 本客户端已持有有效租约（新获取或幂等重入）。
    Leased {
        /// 当前有效 epoch。
        lease_epoch: u64,
    },
    /// 另一客户端持有租约；UI 应提示用户选择“接管”或“只读查看”。
    Conflict {
        /// 当前持有者与 epoch。
        controller: SessionController,
    },
}

impl CoreClient {
    /// 申请会话 controller 租约（幂等；已被其他客户端持有时返回 `leased=false`）。
    pub async fn claim_controller(
        &self,
        session_id: &str,
    ) -> Result<ControllerClaimResult, ClientError> {
        self.call(
            methods::SESSION_CONTROLLER_CLAIM,
            &ControllerClaimParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
            },
        )
        .await
    }

    /// 确保 controller 状态：返回已持有 epoch 或冲突的当前持有者。
    pub async fn ensure_controller(
        &self,
        session_id: &str,
    ) -> Result<ControllerStatus, ClientError> {
        let claim = self.claim_controller(session_id).await?;
        match (claim.leased, claim.controller) {
            (true, Some(controller)) => Ok(ControllerStatus::Leased {
                lease_epoch: controller.lease_epoch,
            }),
            (false, Some(controller)) => Ok(ControllerStatus::Conflict { controller }),
            _ => Err(ClientError::UnexpectedResponse(
                "controller.claim 响应缺少 controller",
            )),
        }
    }

    /// 显式接管 controller：以当前持有者身份调用 transfer，使本客户端获得下一 epoch。
    pub async fn takeover_controller(
        &self,
        session_id: &str,
        current: &SessionController,
    ) -> Result<ControllerMutationResult, ClientError> {
        self.call(
            methods::SESSION_CONTROLLER_TRANSFER,
            &ControllerTransferParams {
                session_id: session_id.to_owned(),
                from_client_id: current.client_id.clone(),
                to_client_id: self.client_id().to_owned(),
                lease_epoch: current.lease_epoch,
            },
        )
        .await
    }

    /// 释放本客户端持有的 controller 租约。
    pub async fn release_controller(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<ControllerMutationResult, ClientError> {
        self.call(
            methods::SESSION_CONTROLLER_RELEASE,
            &ControllerReleaseParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }
}
