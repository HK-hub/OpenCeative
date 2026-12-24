//! Core 与客户端共享的协议类型和 JSON-RPC 信封。
//!
//! 本 crate 是依赖图的叶子：不得依赖存储、运行时、传输或 UI 层。
//! 这里的 Rust 定义是生成 JSON Schema 与后续客户端 SDK 类型的唯一事实源。

#![forbid(unsafe_code)]

mod jsonrpc;
mod schema;
mod types;

pub use jsonrpc::{
    JSON_RPC_VERSION, JsonRpcErrorCode, RequestId, RpcError, RpcNotification, RpcRequest,
    RpcResponse,
};
pub use schema::{ProtocolSchema, schema_bundle};
pub use types::{
    AgentRunStep, ApprovalDecision, ApprovalRequest, ApprovalRisk, ClientInfo, Compaction,
    ControllerClaimParams, ControllerClaimResult, ControllerMutationResult,
    ControllerReleaseParams, ControllerTransferParams, CreateSessionParams, Event, EventKind,
    HealthResult, InitializeParams, InitializeResult, ListEventsParams, ListEventsResult,
    ModeCapabilityPack, PluginDescriptor, Project, ProjectAddParams, ProjectListResult,
    RuntimeStatus, Session, SessionController, SessionCreateResult, SessionIdParams,
    SessionListResult, ToolCall, ToolStatus, ToolTicket, WorktreeRef,
};

/// 在 `initialize` 握手阶段协商的协议版本标识。
pub const PROTOCOL_VERSION: &str = "2026-12-24";

/// Core 在握手时声明的能力标识，客户端与测试必须引用这些常量。
pub mod capabilities {
    /// 客户端可从事件游标继续读取会话事件。
    pub const EVENTS_CURSOR: &str = "events.cursor";
    /// 客户端可申请、释放或移交会话 controller 租约。
    pub const CONTROLLER_LEASE: &str = "controller.lease";
    /// 客户端可注册与查询本地项目。
    pub const PROJECT_MANAGE: &str = "project.manage";
    /// 客户端可创建与查询会话。
    pub const SESSION_MANAGE: &str = "session.manage";
}

/// 协议暴露的稳定 JSON-RPC 方法名。
pub mod methods {
    /// 执行版本协商、认证与能力交换。
    pub const INITIALIZE: &str = "initialize";
    /// 返回本地运行时健康状态，不修改任何状态。
    pub const RUNTIME_HEALTH: &str = "runtime.health";
    /// 注册一个已存在的本地项目目录。
    pub const PROJECT_ADD: &str = "project.add";
    /// 列出已注册的项目。
    pub const PROJECT_LIST: &str = "project.list";
    /// 创建绑定项目与固定工作目录的会话。
    pub const SESSION_CREATE: &str = "session.create";
    /// 按标识读取会话。
    pub const SESSION_GET: &str = "session.get";
    /// 列出全部本地会话。
    pub const SESSION_LIST: &str = "session.list";
    /// 申请会话唯一的 active controller 租约。
    pub const SESSION_CONTROLLER_CLAIM: &str = "session.controller.claim";
    /// 释放调用方持有的 controller 租约。
    pub const SESSION_CONTROLLER_RELEASE: &str = "session.controller.release";
    /// 将 controller 租约移交给另一个客户端。
    pub const SESSION_CONTROLLER_TRANSFER: &str = "session.controller.transfer";
    /// 读取游标之后的会话事件。
    pub const EVENT_LIST: &str = "event.list";
}
