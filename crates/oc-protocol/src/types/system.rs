//! 初始化握手、健康检查与项目协议 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// 附着到 Core 的客户端身份与版本信息。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ClientInfo {
    /// 稳定客户端标识，例如 `opencreative-desktop`。
    pub name: String,
    /// 客户端发布版本。
    pub version: String,
}

/// `initialize` 握手请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitializeParams {
    /// 客户端期望使用的协议版本。
    pub protocol_version: String,
    /// 客户端名称与版本。
    pub client: ClientInfo,
    /// 客户端声明或请求的能力列表。
    #[serde(default)]
    pub capabilities: Vec<String>,
    /// 每次启动生成的本地 IPC Token，不得写入日志或事件。
    pub auth_token: String,
}

/// `initialize` 成功后的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct InitializeResult {
    /// Core 接受的协议版本。
    pub protocol_version: String,
    /// 本地 Core 二进制版本。
    pub server_version: String,
    /// Core 支持的能力名称列表。
    pub capabilities: Vec<String>,
    /// Core 当前 UTC Unix 毫秒时间。
    pub server_time_ms: u64,
}

/// `runtime.health` 暴露的粗粒度运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeStatus {
    /// Core 已完成启动，可以处理请求。
    Ready,
}

/// `runtime.health` 返回的健康快照。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HealthResult {
    /// 当前运行状态。
    pub status: RuntimeStatus,
    /// SQLite 存储是否完成初始化并可查询。
    pub database_ready: bool,
    /// 已持久化的会话数量。
    pub session_count: u64,
    /// 当前是否实际运行在可用的 OS 沙箱中。
    pub sandboxed: bool,
    /// 数据库配置解析出的执行环境：`native` 或 `sandboxed`。
    pub execution_environment: String,
}

/// 注册已存在本地项目目录的参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectAddParams {
    /// 指向项目目录的绝对或相对文件系统路径。
    pub path: String,
    /// 在客户端展示的项目名称。
    pub name: String,
}

/// 已注册的本地项目。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Project {
    /// 稳定项目标识。
    pub id: String,
    /// 规范化后的项目绝对目录路径。
    pub path: String,
    /// 在客户端展示的项目名称。
    pub name: String,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 列出项目的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ProjectListResult {
    /// 按创建顺序排列的项目列表。
    pub projects: Vec<Project>,
}
