//! 通过 Windows 命名管道或 Unix domain socket 连接本地 Core 的薄客户端。
//!
//! 本 crate 只依赖 `oc-protocol`，不理解 SQLite、会话内部状态或 UI。
//! 每个 `LocalClient` 维护顺序请求 ID，并以换行分隔 JSON 与 Core 交换
//! JSON-RPC 2.0 消息。

#![forbid(unsafe_code)]

use futures_util::{SinkExt, StreamExt};
use oc_protocol::{
    ClientInfo, HealthResult, InitializeParams, InitializeResult, MAX_IPC_FRAME_BYTES,
    PROTOCOL_VERSION, RequestId, RpcError, RpcRequest, RpcResponse, capabilities, methods,
};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio_util::codec::{Framed, LinesCodec, LinesCodecError};

#[cfg(unix)]
type PlatformStream = tokio::net::UnixStream;

#[cfg(windows)]
type PlatformStream = tokio::net::windows::named_pipe::NamedPipeClient;

#[cfg(not(any(unix, windows)))]
compile_error!("oc-client 仅支持 Windows 命名管道与 Unix domain socket");

const INITIAL_REQUEST_ID: i64 = 1;
const CLIENT_CAPABILITIES: [&str; 2] =
    [capabilities::EVENTS_CURSOR, capabilities::CONTROLLER_LEASE];

/// 连接本地 Core 的顺序 JSON-RPC 客户端。
pub struct LocalClient {
    framed: Framed<PlatformStream, LinesCodec>,
    next_id: i64,
}

impl LocalClient {
    /// 连接已存在的本地 IPC 端点。
    ///
    /// Windows 端点形如 `\\.\pipe\<name>`；Unix 端点为 socket 文件路径。
    pub async fn connect(endpoint: &str) -> Result<Self, ClientError> {
        #[cfg(unix)]
        let stream = tokio::net::UnixStream::connect(endpoint).await?;
        #[cfg(windows)]
        let stream = tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint)?;

        Ok(Self {
            framed: Framed::new(stream, LinesCodec::new_with_max_length(MAX_IPC_FRAME_BYTES)),
            next_id: INITIAL_REQUEST_ID,
        })
    }

    /// 完成协议版本、认证与能力协商握手。
    pub async fn initialize(
        &mut self,
        client_name: &str,
        client_version: &str,
        auth_token: &str,
    ) -> Result<InitializeResult, ClientError> {
        let params = InitializeParams {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            client: ClientInfo {
                name: client_name.to_owned(),
                version: client_version.to_owned(),
            },
            capabilities: CLIENT_CAPABILITIES
                .iter()
                .map(|capability| (*capability).to_owned())
                .collect(),
            auth_token: auth_token.to_owned(),
        };
        self.call(methods::INITIALIZE, &params).await
    }

    /// 调用 `runtime.health` 并返回类型化健康快照。
    pub async fn health(&mut self) -> Result<HealthResult, ClientError> {
        self.call(methods::RUNTIME_HEALTH, &serde_json::json!({}))
            .await
    }

    /// 发送一次顺序请求并解析类型化结果。
    ///
    /// 服务器返回 JSON-RPC 错误时转换为 [`ClientError::Rpc`]；
    /// 连接在收到匹配响应前关闭时返回 [`ClientError::ConnectionClosed`]。
    pub async fn call<T: DeserializeOwned, P: Serialize>(
        &mut self,
        method: &str,
        params: &P,
    ) -> Result<T, ClientError> {
        let request_id = RequestId::Integer(self.next_id);
        self.next_id = self.next_id.saturating_add(1);
        let request = RpcRequest::from_params(request_id.clone(), method, params)?;

        let line = serde_json::to_string(&request)?;
        self.framed.send(line).await.map_err(map_codec_error)?;

        loop {
            let Some(line) = self.framed.next().await else {
                return Err(ClientError::ConnectionClosed);
            };
            let line = line.map_err(map_codec_error)?;
            let response: RpcResponse = serde_json::from_str(&line)?;
            if response.id != request_id {
                continue;
            }
            if let Some(error) = response.error {
                return Err(ClientError::Rpc(error));
            }
            let result = response
                .result
                .ok_or(ClientError::UnexpectedResponse("响应缺少 result"))?;
            return Ok(serde_json::from_value(result)?);
        }
    }
}

fn map_codec_error(error: LinesCodecError) -> ClientError {
    match error {
        LinesCodecError::Io(error) => ClientError::Io(error),
        LinesCodecError::MaxLineLengthExceeded => ClientError::FrameTooLarge,
    }
}

/// 本地 IPC 客户端错误。
#[derive(Debug, thiserror::Error)]
pub enum ClientError {
    /// 连接、读写等 I/O 失败。
    #[error("IPC I/O 错误：{0}")]
    Io(#[from] std::io::Error),
    /// JSON 序列化或反序列化失败。
    #[error("JSON 编解码错误：{0}")]
    Json(#[from] serde_json::Error),
    /// Core 返回 JSON-RPC 错误。
    #[error("Core 返回 RPC 错误（{code}）：{message}", code = .0.code, message = .0.message)]
    Rpc(RpcError),
    /// 对端在响应到达前关闭了连接。
    #[error("Core 连接已关闭")]
    ConnectionClosed,
    /// 响应信封不符合协议不变量。
    #[error("协议响应无效：{0}")]
    UnexpectedResponse(&'static str),
    /// 接收到的响应帧超过协议上限。
    #[error("IPC 帧超过最大长度限制")]
    FrameTooLarge,
}
