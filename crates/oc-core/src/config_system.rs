//! 数据库配置中心：类型化定义、作用域覆盖、校验、解析、审计与变更服务。
//!
//! Application 层只依赖 [`ConfigStore`]、[`ConfigValidator`] 与 [`ConfigResolver`]；
//! SQLite 仅作为 `ConfigStore` 的一个 Adapter。所有值以 JSON 存储，
//! 但写入前必须按定义类型与约束校验。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Store;

/// 配置键：执行环境选择（`native` 默认 / `sandboxed`）。
pub const KEY_EXECUTION_ENVIRONMENT: &str = "execution.environment";
/// 配置键：沙箱环境文件系统档位。
pub const KEY_EXECUTION_SANDBOX_FILESYSTEM: &str = "execution.sandbox.filesystem";
/// 配置键：是否自动压缩上下文。
pub const KEY_HARNESS_AUTO_COMPACT: &str = "harness.auto_compact";
/// 配置键：模型默认模型标识。
pub const KEY_HARNESS_DEFAULT_MODEL: &str = "harness.default_model";
/// 配置键：命令超时毫秒数。
pub const KEY_TOOLS_COMMAND_TIMEOUT_MS: &str = "tools.command_timeout_ms";
/// 配置键：OpenAI 兼容端点的 API Key 凭据引用。
pub const KEY_PROVIDER_OPENAI_API_KEY: &str = "provider.openai.api_key";
/// 历史查询默认条数上限。
pub const DEFAULT_CONFIG_HISTORY_LIMIT: u32 = 100;
const MAX_CONFIG_HISTORY_LIMIT: u32 = 1_000;
const CREDENTIAL_REF_PREFIX: &str = "credential:";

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

/// 配置存储端口。
pub type ConfigFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 配置持久化端口；SQLite 仅是实现之一。
pub trait ConfigStore: Send + Sync {
    /// 读取配置定义。
    fn get_definition(
        &self,
        config_key: &str,
    ) -> ConfigFuture<'_, Result<Option<ConfigDefinition>, ConfigError>>;
    /// 按分类/标签列出配置定义。
    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> ConfigFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>>;
    /// 读取单个作用域的值。
    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> ConfigFuture<'_, Result<Option<ConfigValue>, ConfigError>>;
    /// 列出某个键的全部作用域覆盖值。
    fn list_values(
        &self,
        config_key: &str,
    ) -> ConfigFuture<'_, Result<Vec<ConfigValue>, ConfigError>>;
    /// 写入覆盖值并记录历史。
    fn set_value(&self, write: ConfigWrite) -> ConfigFuture<'_, Result<ConfigValue, ConfigError>>;
    /// 删除覆盖值并记录历史。
    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> ConfigFuture<'_, Result<bool, ConfigError>>;
    /// 查询配置变更历史。
    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> ConfigFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>>;
}

/// 配置值校验端口。
pub trait ConfigValidator: Send + Sync {
    /// 校验定义、写入作用域与值。
    fn validate(
        &self,
        definition: &ConfigDefinition,
        write: &ConfigWrite,
    ) -> Result<(), ConfigError>;
}

/// 配置解析端口。
pub trait ConfigResolver: Send + Sync {
    /// 按作用域优先级解析有效值。
    fn resolve(
        &self,
        config_key: &str,
        scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, ConfigError>>;
}

/// 默认配置校验器：类型检查、约束检查、只读与凭据引用检查。
#[derive(Debug, Default)]
pub struct DefaultConfigValidator;

impl ConfigValidator for DefaultConfigValidator {
    fn validate(
        &self,
        definition: &ConfigDefinition,
        write: &ConfigWrite,
    ) -> Result<(), ConfigError> {
        if !definition.is_editable || write.scope_type == ConfigScopeType::System {
            return Err(ConfigError::ReadOnly(write.config_key.clone()));
        }
        validate_scope(&write.scope_type, &write.scope_id)?;
        validate_type(definition, &write.value)
    }
}

fn validate_scope(scope_type: &ConfigScopeType, scope_id: &str) -> Result<(), ConfigError> {
    let requires_id = matches!(
        scope_type,
        ConfigScopeType::Project
            | ConfigScopeType::Mode
            | ConfigScopeType::AgentProfile
            | ConfigScopeType::Session
    );
    if requires_id && scope_id.trim().is_empty() {
        return Err(ConfigError::InvalidScope(format!(
            "作用域 {} 需要非空 scope_id",
            scope_type.as_str()
        )));
    }
    if !requires_id && !scope_id.is_empty() {
        return Err(ConfigError::InvalidScope(format!(
            "作用域 {} 的 scope_id 必须为空",
            scope_type.as_str()
        )));
    }
    Ok(())
}

fn validate_type(definition: &ConfigDefinition, value: &Value) -> Result<(), ConfigError> {
    let key = &definition.config_key;
    let type_ok = match definition.value_type {
        ConfigValueType::String | ConfigValueType::Path | ConfigValueType::Enum => {
            value.is_string()
        }
        ConfigValueType::Integer | ConfigValueType::DurationMs => value.is_i64() || value.is_u64(),
        ConfigValueType::Number => value.is_number(),
        ConfigValueType::Boolean => value.is_boolean(),
        ConfigValueType::Json => true,
        ConfigValueType::StringList => value
            .as_array()
            .is_some_and(|items| items.iter().all(Value::is_string)),
        ConfigValueType::CredentialRef => value
            .as_str()
            .is_some_and(|reference| reference.starts_with(CREDENTIAL_REF_PREFIX)),
    };
    if !type_ok {
        return Err(ConfigError::InvalidType(format!(
            "{key} 期望 {}，实际为 {value}",
            definition.value_type.as_str()
        )));
    }

    if let Some(allowed) = definition
        .constraints
        .get("allowed_values")
        .and_then(Value::as_array)
        && !allowed.iter().any(|candidate| candidate == value)
    {
        return Err(ConfigError::InvalidValue(format!(
            "{key} 的值必须是 allowed_values 之一"
        )));
    }
    if let Some(number) = value.as_i64() {
        if let Some(min) = definition.constraints.get("min").and_then(Value::as_i64)
            && number < min
        {
            return Err(ConfigError::InvalidValue(format!("{key} 不能小于 {min}")));
        }
        if let Some(max) = definition.constraints.get("max").and_then(Value::as_i64)
            && number > max
        {
            return Err(ConfigError::InvalidValue(format!("{key} 不能大于 {max}")));
        }
    }
    if let Some(text) = value.as_str()
        && let Some(max_length) = definition
            .constraints
            .get("max_length")
            .and_then(Value::as_u64)
        && u64::try_from(text.chars().count()).unwrap_or(u64::MAX) > max_length
    {
        return Err(ConfigError::InvalidValue(format!(
            "{key} 长度不能超过 {max_length}"
        )));
    }
    if definition.is_secret_ref && definition.value_type != ConfigValueType::CredentialRef {
        return Err(ConfigError::InvalidType(format!(
            "{key} 标记为 secret_ref，但类型不是 credential_ref"
        )));
    }
    Ok(())
}

/// 配置中心应用服务；CLI、GUI、SDK 共用同一套校验/解析/审计能力。
#[derive(Clone)]
pub struct ConfigService {
    store: Arc<dyn ConfigStore>,
    validator: Arc<dyn ConfigValidator>,
}

impl ConfigService {
    /// 创建配置服务。
    pub fn new(store: Arc<dyn ConfigStore>, validator: Arc<dyn ConfigValidator>) -> Self {
        Self { store, validator }
    }

    /// 列出配置定义。
    pub async fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> Result<Vec<ConfigDefinition>, ConfigError> {
        self.store.list_definitions(filter).await
    }

    /// 读取单个配置定义。
    pub async fn get_definition(&self, config_key: &str) -> Result<ConfigDefinition, ConfigError> {
        self.store
            .get_definition(config_key)
            .await?
            .ok_or_else(|| ConfigError::DefinitionNotFound(config_key.to_owned()))
    }

    /// 校验并写入作用域覆盖值。
    pub async fn set(&self, write: ConfigWrite) -> Result<ConfigValue, ConfigError> {
        let definition = self.get_definition(&write.config_key).await?;
        self.validator.validate(&definition, &write)?;
        self.store.set_value(write).await
    }

    /// 删除作用域覆盖值；不存在时返回 `false`。
    pub async fn unset(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> Result<bool, ConfigError> {
        let definition = self.get_definition(config_key).await?;
        if !definition.is_editable || scope_type == ConfigScopeType::System {
            return Err(ConfigError::ReadOnly(config_key.to_owned()));
        }
        validate_scope(&scope_type, scope_id)?;
        self.store
            .delete_value(config_key, scope_type, scope_id)
            .await
    }

    /// 查询配置变更历史。
    pub async fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> Result<Vec<ConfigHistoryEntry>, ConfigError> {
        self.get_definition(config_key).await?;
        self.store.history(config_key, limit).await
    }
}

impl ConfigResolver for ConfigService {
    fn resolve(
        &self,
        config_key: &str,
        scope: &EffectiveScope,
    ) -> ConfigFuture<'_, Result<ResolvedConfig, ConfigError>> {
        let store = Arc::clone(&self.store);
        let config_key = config_key.to_owned();
        let scope = scope.clone();
        Box::pin(async move {
            let definition = store
                .get_definition(&config_key)
                .await?
                .ok_or_else(|| ConfigError::DefinitionNotFound(config_key.clone()))?;
            let values = store.list_values(&config_key).await?;
            let selected = values
                .into_iter()
                .filter(|value| scope_matches(value, &scope))
                .max_by_key(|value| (value.scope_type.priority(), value.updated_at_ms));
            Ok(match selected {
                Some(value) => ResolvedConfig {
                    definition,
                    value: value.value,
                    source_scope_type: Some(value.scope_type),
                    source_scope_id: Some(value.scope_id),
                    source_version: Some(value.version),
                },
                None => ResolvedConfig {
                    definition: definition.clone(),
                    value: definition.default_value.clone(),
                    source_scope_type: None,
                    source_scope_id: None,
                    source_version: None,
                },
            })
        })
    }
}

fn scope_matches(value: &ConfigValue, scope: &EffectiveScope) -> bool {
    match value.scope_type {
        ConfigScopeType::System | ConfigScopeType::User => true,
        ConfigScopeType::Project => scope.project_id.as_deref() == Some(value.scope_id.as_str()),
        ConfigScopeType::Mode => scope.mode.as_deref() == Some(value.scope_id.as_str()),
        ConfigScopeType::AgentProfile => {
            scope.agent_profile.as_deref() == Some(value.scope_id.as_str())
        }
        ConfigScopeType::Session => scope.session_id.as_deref() == Some(value.scope_id.as_str()),
    }
}

/// 解析 CLI/GUI 传入的原始字符串：优先 JSON，失败则视为普通字符串。
pub fn parse_user_config_value(raw: &str) -> Value {
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_owned()))
}

/// 将配置历史条数限制在有效范围内。
pub fn clamp_history_limit(limit: u32) -> u32 {
    if limit == 0 {
        DEFAULT_CONFIG_HISTORY_LIMIT
    } else {
        limit.min(MAX_CONFIG_HISTORY_LIMIT)
    }
}

impl ConfigStore for Store {
    fn get_definition(
        &self,
        config_key: &str,
    ) -> ConfigFuture<'_, Result<Option<ConfigDefinition>, ConfigError>> {
        let key = config_key.to_owned();
        Box::pin(async move { self.config_get_definition(key).await })
    }

    fn list_definitions(
        &self,
        filter: ConfigFilter,
    ) -> ConfigFuture<'_, Result<Vec<ConfigDefinition>, ConfigError>> {
        Box::pin(async move { self.config_list_definitions(filter).await })
    }

    fn get_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> ConfigFuture<'_, Result<Option<ConfigValue>, ConfigError>> {
        let key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move { self.config_get_value(key, scope_type, scope_id).await })
    }

    fn list_values(
        &self,
        config_key: &str,
    ) -> ConfigFuture<'_, Result<Vec<ConfigValue>, ConfigError>> {
        let key = config_key.to_owned();
        Box::pin(async move { self.config_list_values(key).await })
    }

    fn set_value(&self, write: ConfigWrite) -> ConfigFuture<'_, Result<ConfigValue, ConfigError>> {
        Box::pin(async move { self.config_set_value(write).await })
    }

    fn delete_value(
        &self,
        config_key: &str,
        scope_type: ConfigScopeType,
        scope_id: &str,
    ) -> ConfigFuture<'_, Result<bool, ConfigError>> {
        let key = config_key.to_owned();
        let scope_id = scope_id.to_owned();
        Box::pin(async move { self.config_delete_value(key, scope_type, scope_id).await })
    }

    fn history(
        &self,
        config_key: &str,
        limit: u32,
    ) -> ConfigFuture<'_, Result<Vec<ConfigHistoryEntry>, ConfigError>> {
        let key = config_key.to_owned();
        Box::pin(async move { self.config_history(key, limit).await })
    }
}
