//! ACP 会话后端：映射 Core 的脚手架会话、turn 取消与最终答复。

use std::sync::Arc;

use agent_client_protocol::schema::v1 as acp;
use agent_client_protocol::{Client, ConnectionTo};
use oc_protocol::{CreateSessionParams, TurnResultStatus};

use crate::harness::HarnessError;
use crate::harness::driver::StateMachineAgentLoop;
use crate::rpc::CoreService;

use super::AcpError;
use super::content::convert_prompt;

const ACP_SESSION_TITLE: &str = "ACP Session";

/// ACP 请求到 Core 运行时的适配后端。
pub(super) struct AcpBackend {
    service: Arc<CoreService>,
}

impl AcpBackend {
    pub(super) fn new(service: Arc<CoreService>) -> Self {
        Self { service }
    }

    /// 为客户端工作目录创建（或复用项目后创建）Core 会话。
    pub(super) async fn new_session(
        &self,
        request: acp::NewSessionRequest,
    ) -> Result<acp::SessionId, AcpError> {
        if !request.mcp_servers.is_empty() {
            return Err(AcpError::InvalidRequest(
                "ACP 适配器暂不支持客户端注入 MCP 服务器".to_owned(),
            ));
        }
        if !request.additional_directories.is_empty() {
            return Err(AcpError::InvalidRequest(
                "ACP 适配器暂不支持 additionalDirectories".to_owned(),
            ));
        }
        if !request.cwd.is_absolute() {
            return Err(AcpError::InvalidRequest(format!(
                "ACP session/new cwd 必须为绝对路径：{}",
                request.cwd.display()
            )));
        }
        let cwd = std::fs::canonicalize(&request.cwd).map_err(|error| {
            AcpError::InvalidRequest(format!(
                "ACP session/new cwd 无效：{}（{error}）",
                request.cwd.display()
            ))
        })?;
        if !cwd.is_dir() {
            return Err(AcpError::InvalidRequest(format!(
                "ACP session/new cwd 不是目录：{}",
                cwd.display()
            )));
        }
        let cwd_text = cwd.to_string_lossy().into_owned();
        let project_name = cwd
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| "acp-project".to_owned());
        let project = self
            .service
            .repositories
            .projects
            .add_project(cwd_text.clone(), project_name)
            .await?;
        let session = self
            .service
            .repositories
            .sessions
            .create_session(CreateSessionParams {
                project_id: project.id,
                title: ACP_SESSION_TITLE.to_owned(),
                mode: None,
                agent_profile: None,
                cwd: Some(cwd_text),
                additional_dirs: Vec::new(),
                worktree: None,
            })
            .await?;
        Ok(acp::SessionId::new(session.id))
    }

    /// 执行一轮提示词并在完成后通过 `session/update` 发送最终答复。
    pub(super) async fn prompt(
        &self,
        request: acp::PromptRequest,
        connection: &ConnectionTo<Client>,
    ) -> Result<acp::PromptResponse, AcpError> {
        let session_id = request.session_id.0.to_string();
        if self
            .service
            .repositories
            .sessions
            .get_session(&session_id)
            .await?
            .is_none()
        {
            return Err(AcpError::InvalidRequest(format!(
                "ACP 会话不存在：{session_id}"
            )));
        }
        let (prompt, attachments) = convert_prompt(request.prompt)?;
        if prompt.trim().is_empty() && attachments.is_empty() {
            return Err(AcpError::InvalidRequest("提示词不能为空".to_owned()));
        }
        let (cancel_rx, _guard) = self
            .service
            .harness
            .turns
            .try_start(&session_id)
            .map_err(AcpError::Turn)?;
        let driver = StateMachineAgentLoop::from_harness(&self.service.harness);
        let result = driver
            .run_turn_with_attachments(&session_id, prompt, attachments, cancel_rx)
            .await;
        match result {
            Ok(turn) => {
                if !turn.final_response.is_empty() {
                    let update = acp::SessionUpdate::AgentMessageChunk(acp::ContentChunk::new(
                        acp::ContentBlock::Text(acp::TextContent::new(turn.final_response)),
                    ));
                    connection
                        .send_notification(acp::SessionNotification::new(
                            request.session_id.clone(),
                            update,
                        ))
                        .map_err(|error| AcpError::Protocol(error.to_string()))?;
                }
                let stop_reason = if turn.status == TurnResultStatus::Cancelled {
                    acp::StopReason::Cancelled
                } else {
                    acp::StopReason::EndTurn
                };
                Ok(acp::PromptResponse::new(stop_reason))
            }
            Err(HarnessError::Cancelled) => {
                Ok(acp::PromptResponse::new(acp::StopReason::Cancelled))
            }
            Err(error) => Err(AcpError::Turn(error)),
        }
    }

    /// 通过 Core `TurnRegistry` 取消指定会话的进行中 turn。
    pub(super) fn cancel(&self, session_id: &acp::SessionId) {
        let cancelled = self.service.harness.turns.cancel(&session_id.0);
        if !cancelled {
            tracing::debug!(session_id = %session_id.0, "ACP session/cancel 时无运行中 turn");
        }
    }
}
