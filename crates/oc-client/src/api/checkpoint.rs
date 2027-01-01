//! 会话检查点（列表、预览、创建、恢复与删除）的类型化方法。

use oc_protocol::{
    CheckpointCreateParams, CheckpointCreateResult, CheckpointDeleteParams, CheckpointDeleteResult,
    CheckpointListParams, CheckpointListResult, CheckpointPreview, CheckpointPreviewParams,
    CheckpointRestoreParams, CheckpointRestoreResult, methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 列出会话检查点（按序号倒序）。
    pub async fn list_checkpoints(
        &self,
        session_id: &str,
    ) -> Result<Vec<oc_protocol::CheckpointSummary>, ClientError> {
        let result: CheckpointListResult = self
            .call(
                methods::SESSION_CHECKPOINT_LIST,
                &CheckpointListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.checkpoints)
    }

    /// 预览恢复到指定检查点的影响（只读，不修改状态）。
    pub async fn preview_checkpoint(
        &self,
        session_id: &str,
        checkpoint_id: &str,
    ) -> Result<CheckpointPreview, ClientError> {
        self.call(
            methods::SESSION_CHECKPOINT_PREVIEW,
            &CheckpointPreviewParams {
                session_id: session_id.to_owned(),
                checkpoint_id: checkpoint_id.to_owned(),
            },
        )
        .await
    }

    /// 手动创建检查点（需 controller 有效 epoch）。
    pub async fn create_checkpoint(
        &self,
        session_id: &str,
        lease_epoch: u64,
        label: Option<String>,
    ) -> Result<CheckpointCreateResult, ClientError> {
        self.call(
            methods::SESSION_CHECKPOINT_CREATE,
            &CheckpointCreateParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                label,
            },
        )
        .await
    }

    /// 恢复到指定检查点（对话、工作区与待办恢复开关由调用方决定）。
    pub async fn restore_checkpoint(
        &self,
        session_id: &str,
        lease_epoch: u64,
        checkpoint_id: &str,
        restore_conversation: bool,
        restore_workspace: bool,
        restore_todos: bool,
    ) -> Result<CheckpointRestoreResult, ClientError> {
        self.call(
            methods::SESSION_CHECKPOINT_RESTORE,
            &CheckpointRestoreParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                checkpoint_id: checkpoint_id.to_owned(),
                restore_conversation,
                restore_workspace,
                restore_todos,
            },
        )
        .await
    }

    /// 删除指定检查点（需 controller 有效 epoch）。
    pub async fn delete_checkpoint(
        &self,
        session_id: &str,
        lease_epoch: u64,
        checkpoint_id: &str,
    ) -> Result<CheckpointDeleteResult, ClientError> {
        self.call(
            methods::SESSION_CHECKPOINT_DELETE,
            &CheckpointDeleteParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                checkpoint_id: checkpoint_id.to_owned(),
            },
        )
        .await
    }
}
