//! 配置中心 DTO、作用域、解析结果与错误类型。

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 配置未来值类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigValueType {
    /// 字符串。
    String,
    /// 整数。
    Integer,
    /// 浮点数。
    Number,
    /// 布尔值。
    Boolean,
    /// 有限枚举字符串。
    Enum,
    /// 任意 JSON 值。
    Json,
    /// 毫秒时长（整数）。
    DurationMs,
    /// 文件系统路径字符串。
    Path,
    /// 字符串数组。
    StringList,
    /// 凭据引用（禁止明文）。
    CredentialRef,
}

impl ConfigValueType {
    /// 转换为数据库存储的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::String => "string",
            Self::Integer => "integer",
            Self::Number => "number",
            Self::Boolean => "boolean",
            Self::Enum => "enum",
            Self::Json => "json",
            Self::DurationMs => "duration_ms",
            Self::Path => "path",
            Self::StringList => "string_list",
            Self::CredentialRef => "credential_ref",
        }
    }

    /// 从数据库字符串解析类型。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "string" => Some(Self::String),
            "integer" => Some(Self::Integer),
            "number" => Some(Self::Number),
            "boolean" => Some(Self::Boolean),
            "enum" => Some(Self::Enum),
            "json" => Some(Self::Json),
            "duration_ms" => Some(Self::DurationMs),
            "path" => Some(Self::Path),
            "string_list" => Some(Self::StringList),
            "credential_ref" => Some(Self::CredentialRef),
            _ => None,
        }
    }
}

/// 配置覆盖值的作用域类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfigScopeType {
    /// 系统/默认作用域（只读种子）。
    System,
    /// 用户级。
    User,
    /// 项目级。
    Project,
    /// 模式级（如 code/work/design）。
    Mode,
    /// Agent Profile 级。
    AgentProfile,
    /// 单会话级。
    Session,
}

impl ConfigScopeType {
    /// 优先级数值，越大越优先。
    pub fn priority(self) -> u8 {
        match self {
            Self::System => 0,
            Self::User => 1,
            Self::Project => 2,
            Self::Mode => 3,
            Self::AgentProfile => 4,
            Self::Session => 5,
        }
    }

    /// 转换为数据库存储的稳定字符串。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::User => "user",
            Self::Project => "project",
            Self::Mode => "mode",
            Self::AgentProfile => "agent_profile",
            Self::Session => "session",
        }
    }

    /// 从数据库字符串解析作用域类型。
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "user" => Some(Self::User),
            "project" => Some(Self::Project),
            "mode" => Some(Self::Mode),
            "agent_profile" => Some(Self::AgentProfile),
            "session" => Some(Self::Session),
            _ => None,
        }
    }
}

/// 单个配置的定义与元数据。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigDefinition {
    /// 全局唯一配置键。
    pub config_key: String,
    /// 配置分类。
    pub category: String,
    /// 标签列表。
    pub tags: Vec<String>,
    /// 值类型。
    pub value_type: ConfigValueType,
    /// 默认值。
    pub default_value: Value,
    /// 中文说明。
    pub description: String,
    /// 约束（如 allowed_values/min/max）。
    pub constraints: Value,
    /// 是否为凭据引用类型。
    pub is_secret_ref: bool,
    /// 是否允许用户修改。
    pub is_editable: bool,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// 某个作用域下的配置覆盖值。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigValue {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: ConfigScopeType,
    /// 作用域 ID（user/system 为空字符串）。
    pub scope_id: String,
    /// JSON 编码的值。
    pub value: Value,
    /// 乐观并发版本。
    pub version: u64,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// 配置定义查询过滤条件。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigFilter {
    /// 按分类过滤。
    pub category: Option<String>,
    /// 按标签过滤（tags 数组包含该标签）。
    pub tag: Option<String>,
}

/// 一次配置写入请求。
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigWrite {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: ConfigScopeType,
    /// 作用域 ID。
    pub scope_id: String,
    /// 新值。
    pub value: Value,
    /// 可选期望版本，用于乐观并发控制。
    pub expected_version: Option<u64>,
    /// 操作者标识。
    pub actor: String,
    /// 变更说明。
    pub reason: Option<String>,
}

/// 配置变更历史记录。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConfigHistoryEntry {
    /// 历史记录 ID。
    pub id: String,
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: ConfigScopeType,
    /// 作用域 ID。
    pub scope_id: String,
    /// 变更前值。
    pub old_value: Option<Value>,
    /// 变更后值；删除时为 `None`。
    pub new_value: Option<Value>,
    /// 操作者。
    pub actor: String,
    /// 变更说明。
    pub reason: Option<String>,
    /// 变更时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// 解析有效配置时的上下文作用域。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectiveScope {
    /// 当前项目 ID。
    pub project_id: Option<String>,
    /// 当前模式 ID。
    pub mode: Option<String>,
    /// 当前 Agent Profile ID。
    pub agent_profile: Option<String>,
    /// 当前会话 ID。
    pub session_id: Option<String>,
}

/// 解析后的有效配置及其来源。
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ResolvedConfig {
    /// 配置定义。
    pub definition: ConfigDefinition,
    /// 最终生效值。
    pub value: Value,
    /// 覆盖来源作用域；使用默认值时为 `None`。
    pub source_scope_type: Option<ConfigScopeType>,
    /// 覆盖来源作用域 ID。
    pub source_scope_id: Option<String>,
    /// 覆盖记录版本。
    pub source_version: Option<u64>,
}

/// 配置中心错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ConfigError {
    /// 底层存储错误。
    #[error("配置存储错误：{0}")]
    Store(String),
    /// 配置定义不存在。
    #[error("配置定义不存在：{0}")]
    DefinitionNotFound(String),
    /// 配置值不存在。
    #[error("配置值不存在：{0}")]
    ValueNotFound(String),
    /// 类型错误。
    #[error("配置类型错误：{0}")]
    InvalidType(String),
    /// 值不满足约束。
    #[error("配置值无效：{0}")]
    InvalidValue(String),
    /// 配置或作用域只读。
    #[error("配置只读：{0}")]
    ReadOnly(String),
    /// 乐观并发版本冲突。
    #[error("配置版本冲突：期望 {expected}，当前 {actual}")]
    VersionConflict {
        /// 写入方期望的版本。
        expected: u64,
        /// 存储中的实际版本。
        actual: u64,
    },
    /// 作用域无效。
    #[error("配置作用域无效：{0}")]
    InvalidScope(String),
}
