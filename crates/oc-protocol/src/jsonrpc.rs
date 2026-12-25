//! JSON-RPC 2.0 信封与标准错误码。
//!
//! 信封本身与传输无关：本地 IPC 使用按行分隔的 JSON 进行封装，
//! 测试也可以直接序列化这些结构。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 每个请求与响应信封都必须携带的 JSON-RPC 版本字符串。
pub const JSON_RPC_VERSION: &str = "2.0";

/// 用于关联请求与响应的标识。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum RequestId {
    /// 字符串类型请求标识。
    String(String),
    /// 整数类型请求标识。
    Integer(i64),
    /// 请求标识未知时用于解析错误的空标识。
    Null,
}

/// 客户端发送给 Core 的 JSON-RPC 请求。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RpcRequest {
    /// 协议信封版本，必须等于 [`JSON_RPC_VERSION`]。
    pub jsonrpc: String,
    /// 客户端提供的请求标识，Core 在响应中原样返回。
    pub id: RequestId,
    /// 协议方法名。
    pub method: String,
    /// 以 JSON 编码的方法参数。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl RpcRequest {
    /// 将类型化参数序列化为 JSON-RPC 请求信封。
    ///
    /// 当 `params` 无法表示为 JSON 时返回序列化错误。
    pub fn from_params<P: Serialize>(
        id: RequestId,
        method: &str,
        params: &P,
    ) -> Result<Self, serde_json::Error> {
        Ok(Self {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            method: method.to_owned(),
            params: Some(serde_json::to_value(params)?),
        })
    }
}

/// 不需要响应的 JSON-RPC 通知。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RpcNotification {
    /// 协议信封版本，必须等于 [`JSON_RPC_VERSION`]。
    pub jsonrpc: String,
    /// 协议方法名或事件名。
    pub method: String,
    /// 以 JSON 编码的通知载荷。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

/// 失败响应携带的 JSON-RPC 错误对象。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RpcError {
    /// 稳定的 JSON-RPC 或应用错误码。
    pub code: i32,
    /// 面向人的诊断信息，不得包含密钥等敏感数据。
    pub message: String,
    /// 可选择返回给客户端的结构化安全错误详情。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcError {
    /// 创建不带结构化数据的错误。
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
}

/// JSON-RPC 响应，`result` 与 `error` 必须且只能出现一个。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct RpcResponse {
    /// 协议信封版本，必须等于 [`JSON_RPC_VERSION`]。
    pub jsonrpc: String,
    /// 与原始请求匹配的标识；解析错误时为空标识。
    pub id: RequestId,
    /// 成功结果载荷；错误响应中省略。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// 失败载荷；成功响应中省略。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

impl RpcResponse {
    /// 将类型化结果序列化为成功的 JSON-RPC 响应。
    pub fn success<T: Serialize>(id: RequestId, result: &T) -> Result<Self, serde_json::Error> {
        Ok(Self {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            result: Some(serde_json::to_value(result)?),
            error: None,
        })
    }

    /// 创建不携带结果载荷的错误响应。
    pub fn error(id: RequestId, error: RpcError) -> Self {
        Self {
            jsonrpc: JSON_RPC_VERSION.to_owned(),
            id,
            result: None,
            error: Some(error),
        }
    }
}

/// OpenCreative JSON-RPC 处理器使用的稳定错误码。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct JsonRpcErrorCode;

impl JsonRpcErrorCode {
    /// JSON-RPC 标准解析错误。
    pub const PARSE_ERROR: i32 = -32700;
    /// JSON-RPC 标准无效请求错误。
    pub const INVALID_REQUEST: i32 = -32600;
    /// JSON-RPC 标准方法不存在错误。
    pub const METHOD_NOT_FOUND: i32 = -32601;
    /// JSON-RPC 标准参数无效错误。
    pub const INVALID_PARAMS: i32 = -32602;
    /// JSON-RPC 标准内部错误。
    pub const INTERNAL_ERROR: i32 = -32603;
    /// 本地 IPC 认证 Token 缺失或无效。
    pub const UNAUTHORIZED: i32 = -32001;
    /// 客户端与 Core 的协议版本不兼容。
    pub const PROTOCOL_VERSION_MISMATCH: i32 = -32002;
    /// 请求的项目、会话或事件流不存在。
    pub const NOT_FOUND: i32 = -32004;
    /// 当前状态不允许该操作，例如会话已有运行中的 turn。
    pub const CONFLICT: i32 = -32009;
    /// Core 尚未配置可用的 Provider。
    pub const PROVIDER_NOT_CONFIGURED: i32 = -32010;
    /// Provider 调用失败或返回无法解析的数据。
    pub const PROVIDER_ERROR: i32 = -32011;
    /// Agent turn 因预算、协议或内部错误失败。
    pub const TURN_FAILED: i32 = -32012;
}
