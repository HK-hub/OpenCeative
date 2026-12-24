//! Core 的领域常量与稳定键名。
//!
//! 协议方法/能力常量来自 `oc-protocol`；本模块只存放 Core 自身的不变量
//! 与策略默认值，避免在 SQL、事件与 RPC 中散落魔法字符串。

use oc_protocol::capabilities;

/// 查询事件时未显式指定 `limit` 使用的默认分页大小。
pub const DEFAULT_EVENT_PAGE_LIMIT: u32 = 100;

/// 单次事件查询允许的最大分页大小。
pub const MAX_EVENT_PAGE_LIMIT: u32 = 1_000;

/// v1 不提供 OS 级沙箱，健康检查必须如实暴露该状态。
pub const OS_SANDBOX_AVAILABLE: bool = false;

/// Core 在握手阶段声明支持的能力列表。
pub const SUPPORTED_CAPABILITIES: [&str; 4] = [
    capabilities::EVENTS_CURSOR,
    capabilities::CONTROLLER_LEASE,
    capabilities::PROJECT_MANAGE,
    capabilities::SESSION_MANAGE,
];

pub(crate) mod event_kind {
    pub(crate) const SESSION_CREATED: &str = "session_created";
    pub(crate) const CONTROLLER_CLAIMED: &str = "controller_claimed";
    pub(crate) const CONTROLLER_RELEASED: &str = "controller_released";
    pub(crate) const CONTROLLER_TRANSFERRED: &str = "controller_transferred";
}

pub(crate) mod event_payload {
    pub(crate) const TITLE: &str = "title";
    pub(crate) const CWD: &str = "cwd";
    pub(crate) const CLIENT_ID: &str = "client_id";
    pub(crate) const LEASE_EPOCH: &str = "lease_epoch";
    pub(crate) const FROM_CLIENT_ID: &str = "from_client_id";
    pub(crate) const TO_CLIENT_ID: &str = "to_client_id";
}

pub(crate) mod error_message {
    pub(crate) const INVALID_JSON_RPC_VERSION: &str = "只支持 JSON-RPC 2.0";
    pub(crate) const NOT_INITIALIZED: &str = "连接尚未完成 initialize 握手";
    pub(crate) const INVALID_AUTH_TOKEN: &str = "认证失败";
    pub(crate) const PROTOCOL_VERSION_MISMATCH: &str = "客户端与 Core 协议版本不兼容";
    pub(crate) const UNKNOWN_METHOD: &str = "未知方法";
    pub(crate) const INVALID_PARAMS: &str = "请求参数无效";
    pub(crate) const INTERNAL_ERROR: &str = "Core 内部错误";
    pub(crate) const NOT_FOUND: &str = "目标资源不存在";
    pub(crate) const RESULT_SERIALIZATION_FAILED: &str = "结果序列化失败";
}
