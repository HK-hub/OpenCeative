//! 客户端错误类型。

use oc_protocol::RpcError;

/// 本地客户端错误。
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
    /// 通知/事件负载不符合协议。
    #[error("协议负载无效：{0}")]
    Protocol(String),
    /// 启动或管理 Core 子进程失败。
    #[error("Core 启动失败：{0}")]
    Launch(String),
    /// 等待 Core 就绪超时。
    #[error("等待 Core 超时：{0}")]
    Timeout(String),
}
