//! 配置中心 RPC 与 DTO。

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// 配置中心 RPC 未显式传入操作者时使用的默认标识。
pub const DEFAULT_CONFIG_ACTOR: &str = "rpc";

fn default_config_actor() -> String {
    DEFAULT_CONFIG_ACTOR.to_owned()
}

/// `config.list` 请求参数。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigListParams {
    /// 按分类过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// 按标签过滤。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
}

/// 协议暴露的配置定义 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigDefinitionDto {
    /// 配置键。
    pub config_key: String,
    /// 分类。
    pub category: String,
    /// 标签列表。
    pub tags: Vec<String>,
    /// 值类型字符串。
    pub value_type: String,
    /// 默认值。
    pub default_value: Value,
    /// 中文说明。
    pub description: String,
    /// 约束条件。
    pub constraints: Value,
    /// 是否为凭据引用。
    pub is_secret_ref: bool,
    /// 是否允许用户修改。
    pub is_editable: bool,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `config.list` 返回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigListResult {
    /// 配置定义列表。
    pub definitions: Vec<ConfigDefinitionDto>,
}

/// `config.get` 请求参数；上下文参数用于计算作用域优先级。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigGetParams {
    /// 配置键。
    pub config_key: String,
    /// 当前项目 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_id: Option<String>,
    /// 当前模式 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// 当前 Agent Profile ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_profile: Option<String>,
    /// 当前会话 ID。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
}

/// 解析后的有效配置 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigResolvedDto {
    /// 配置定义。
    pub definition: ConfigDefinitionDto,
    /// 最终生效值。
    pub value: Value,
    /// 覆盖来源作用域类型。
    pub source_scope_type: Option<String>,
    /// 覆盖来源作用域 ID。
    pub source_scope_id: Option<String>,
    /// 覆盖记录版本。
    pub source_version: Option<u64>,
}

/// `config.set` 请求参数。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigSetParams {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型：user/project/mode/agent_profile/session。
    pub scope_type: String,
    /// 作用域 ID；user 为空字符串。
    #[serde(default)]
    pub scope_id: String,
    /// 新值。
    pub value: Value,
    /// 乐观并发期望版本。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_version: Option<u64>,
    /// 操作者标识。
    #[serde(default = "default_config_actor")]
    pub actor: String,
    /// 变更说明。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// 配置覆盖值 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigValueDto {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    pub scope_id: String,
    /// JSON 值。
    pub value: Value,
    /// 乐观并发版本。
    pub version: u64,
    /// 创建时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
    /// 更新时间，UTC Unix 毫秒。
    pub updated_at_ms: u64,
}

/// `config.unset` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigUnsetParams {
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    #[serde(default)]
    pub scope_id: String,
}

/// `config.unset` 返回结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigUnsetResult {
    /// 是否删除了已有覆盖值。
    pub removed: bool,
}

/// `config.history` 请求参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryParams {
    /// 配置键。
    pub config_key: String,
    /// 最多返回条数；`None` 使用默认上限。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<u32>,
}

/// 配置历史记录 DTO。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryEntryDto {
    /// 历史记录 ID。
    pub id: String,
    /// 配置键。
    pub config_key: String,
    /// 作用域类型。
    pub scope_type: String,
    /// 作用域 ID。
    pub scope_id: String,
    /// 变更前值。
    pub old_value: Option<Value>,
    /// 变更后值。
    pub new_value: Option<Value>,
    /// 操作者。
    pub actor: String,
    /// 变更说明。
    pub reason: Option<String>,
    /// 变更时间，UTC Unix 毫秒。
    pub created_at_ms: u64,
}

/// `config.history` 返回结果。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct ConfigHistoryResult {
    /// 历史记录列表（最新在前）。
    pub entries: Vec<ConfigHistoryEntryDto>,
}
