//! `/btw` 一次性侧问 RPC DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// `session.btw` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionBtwParams {
    /// 目标会话标识。
    pub session_id: String,
    /// 调用方客户端标识。
    pub client_id: String,
    /// 调用方当前持有的 controller 租约 epoch。
    pub lease_epoch: u64,
    /// 侧问问题。
    pub question: String,
}

/// `session.btw` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct SessionBtwResult {
    /// 一次性生成的回答；不写入会话历史。
    pub answer: String,
}
