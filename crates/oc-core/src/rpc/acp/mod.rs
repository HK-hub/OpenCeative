//! ACP（Agent Client Protocol）v1 适配器：复用官方 `agent-client-protocol` crate，
//! 让编辑器等 ACP 客户端通过 stdio 驱动 OpenCreative 会话。
//!
//! 支持范围：`initialize`、`session/new`、`session/prompt`、`session/cancel`。
//! `session/prompt` 在完成后以 `session/update` 的 `agent_message_chunk` 返回最终答复；
//! 取消通过 Core 的 `TurnRegistry` 传播。客户端注入 MCP 服务器与 audio 内容块
//! 暂不支持并返回可读错误；不支持 `session/load`（`load_session=false`）。

mod backend;
mod content;

use std::sync::Arc;

use agent_client_protocol::schema::v1 as acp;
use agent_client_protocol::{
    Agent, Error as AcpProtocolError, Result as AcpProtocolResult, Stdio, on_receive_notification,
    on_receive_request,
};

use crate::rpc::CoreService;

use backend::AcpBackend;
use content::convert_prompt;

/// ACP 适配器错误。
#[derive(Debug, thiserror::Error)]
pub enum AcpError {
    /// 请求参数或能力不受支持。
    #[error("ACP 请求无效：{0}")]
    InvalidRequest(String),
    /// 存储访问失败。
    #[error("ACP 存储错误：{0}")]
    Store(#[from] crate::domain::error::StoreError),
    /// Agent turn 执行失败。
    #[error("ACP turn 执行失败：{0}")]
    Turn(#[from] crate::harness::HarnessError),
    /// ACP 协议传输错误。
    #[error("ACP 协议错误：{0}")]
    Protocol(String),
}

impl AcpError {
    fn into_protocol(self) -> AcpProtocolError {
        match self {
            Self::InvalidRequest(message) => AcpProtocolError::invalid_params().data(message),
            other => AcpProtocolError::internal_error().data(other.to_string()),
        }
    }
}

/// 在 stdin/stdout 上运行 ACP v1 服务，直到客户端关闭连接。
pub async fn run_acp_stdio(service: Arc<CoreService>) -> Result<(), AcpError> {
    let backend = Arc::new(AcpBackend::new(service));
    let new_backend = Arc::clone(&backend);
    let prompt_backend = Arc::clone(&backend);
    let cancel_backend = Arc::clone(&backend);
    let result: AcpProtocolResult<()> = Agent
        .builder()
        .name("opencreative-acp")
        .on_receive_request(
            async move |initialize: acp::InitializeRequest, responder, _cx| {
                let capabilities = acp::AgentCapabilities::new().prompt_capabilities(
                    acp::PromptCapabilities::new()
                        .image(true)
                        .embedded_context(true),
                );
                responder.respond(
                    acp::InitializeResponse::new(initialize.protocol_version)
                        .agent_capabilities(capabilities)
                        .agent_info(acp::Implementation::new(
                            "opencreative",
                            env!("CARGO_PKG_VERSION"),
                        )),
                )
            },
            on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::NewSessionRequest, responder, _cx| match new_backend
                .new_session(request)
                .await
            {
                Ok(session_id) => responder.respond(acp::NewSessionResponse::new(session_id)),
                Err(error) => responder.respond_with_error(error.into_protocol()),
            },
            on_receive_request!(),
        )
        .on_receive_request(
            async move |request: acp::PromptRequest, responder, cx| match prompt_backend
                .prompt(request, &cx)
                .await
            {
                Ok(response) => responder.respond(response),
                Err(error) => responder.respond_with_error(error.into_protocol()),
            },
            on_receive_request!(),
        )
        .on_receive_notification(
            async move |notification: acp::CancelNotification, _cx| {
                cancel_backend.cancel(&notification.session_id);
                Ok(())
            },
            on_receive_notification!(),
        )
        .connect_to(Stdio::new())
        .await;
    result.map_err(|error| AcpError::Protocol(error.to_string()))
}

/// 供测试与嵌入方复用的内容转换入口。
pub fn prompt_to_input(
    blocks: Vec<acp::ContentBlock>,
) -> Result<(String, Vec<oc_protocol::MessageAttachment>), AcpError> {
    convert_prompt(blocks)
}
