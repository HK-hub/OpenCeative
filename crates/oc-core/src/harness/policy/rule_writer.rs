//! 审批记忆规则写入端口与配置中心适配器。

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use crate::config_system::{
    ConfigError, ConfigScopeType, ConfigService, ConfigValue, ConfigWrite, EffectiveScope,
    KEY_PERMISSION_RULES,
};
use crate::domain::repositories::ConfigRepository;

use super::settings::{PermissionRuleConfig, PermissionScopeConfig, PermissionSubjectConfig};
use super::types::PolicyAction;

/// 规则写入异步结果。
pub type PermissionRuleWriteFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 审批记忆规则写入请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRuleWriteRequest {
    /// 当前会话标识。
    pub session_id: String,
    /// 当前生效作用域，用于合并已有规则。
    pub effective_scope: EffectiveScope,
    /// 被允许的工具名称。
    pub tool_name: String,
    /// true 写入用户级永久规则；false 写入会话级规则。
    pub permanent: bool,
}

/// 审批允许规则写入端口。
pub trait PermissionRuleWriter: Send + Sync {
    /// 追加一条 allow 规则；相同 id 幂等覆盖。
    fn append_approval_rule(
        &self,
        request: ApprovalRuleWriteRequest,
    ) -> PermissionRuleWriteFuture<'_, Result<(), PermissionRuleWriteError>>;
}

/// 审批规则写入错误。
#[derive(Debug, thiserror::Error)]
pub enum PermissionRuleWriteError {
    /// 请求缺少必要作用域字段。
    #[error("审批规则作用域无效：{0}")]
    InvalidScope(String),
    /// 配置中心读写失败。
    #[error("审批规则写入配置中心失败：{0}")]
    Config(#[from] ConfigError),
    /// 规则序列化失败。
    #[error("审批规则序列化失败：{0}")]
    Serialization(String),
}

/// 基于配置中心的审批规则写入器。
pub struct ConfigPermissionRuleWriter {
    configs: Arc<dyn ConfigRepository>,
    service: Arc<ConfigService>,
}

impl ConfigPermissionRuleWriter {
    /// 使用配置仓储与配置服务创建写入器。
    pub fn new(configs: Arc<dyn ConfigRepository>, service: Arc<ConfigService>) -> Self {
        Self { configs, service }
    }

    async fn merged_rules(
        &self,
        scope: &EffectiveScope,
    ) -> Result<Vec<PermissionRuleConfig>, PermissionRuleWriteError> {
        let mut values: Vec<ConfigValue> = self
            .configs
            .list_values(KEY_PERMISSION_RULES)
            .await?
            .into_iter()
            .filter(|value| scope_matches(value, scope))
            .collect();
        values.sort_by_key(|value| (value.scope_type.priority(), value.updated_at_ms));
        let mut merged = Vec::new();
        for value in values {
            let rules: Vec<PermissionRuleConfig> = serde_json::from_value(value.value)
                .map_err(|error| PermissionRuleWriteError::Serialization(error.to_string()))?;
            for rule in rules {
                merged.retain(|existing: &PermissionRuleConfig| existing.id != rule.id);
                merged.push(rule);
            }
        }
        Ok(merged)
    }

    async fn append_once(
        &self,
        request: &ApprovalRuleWriteRequest,
    ) -> Result<(), PermissionRuleWriteError> {
        let (scope_type, scope_id) = if request.permanent {
            (ConfigScopeType::User, String::new())
        } else {
            let session_id = request
                .effective_scope
                .session_id
                .clone()
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    PermissionRuleWriteError::InvalidScope(
                        "会话级审批规则缺少 session_id".to_owned(),
                    )
                })?;
            (ConfigScopeType::Session, session_id)
        };
        let mut rules = self.merged_rules(&request.effective_scope).await?;
        let rule_id = if request.permanent {
            format!("approval:always:{}", request.tool_name)
        } else {
            format!("approval:session:{}:{}", scope_id, request.tool_name)
        };
        rules.retain(|rule| rule.id != rule_id);
        rules.push(PermissionRuleConfig {
            id: rule_id,
            subject: PermissionSubjectConfig::Tool {
                tool: request.tool_name.clone(),
            },
            scope: PermissionScopeConfig {
                session_id: (!request.permanent).then(|| scope_id.clone()),
                ..PermissionScopeConfig::default()
            },
            effect: PolicyAction::Allow,
            priority: 50,
            reason: Some(if request.permanent {
                format!("用户在审批中始终允许工具 {}", request.tool_name)
            } else {
                format!("用户在审批中允许本会话使用工具 {}", request.tool_name)
            }),
            approval_ttl_ms: None,
        });
        let version = self
            .configs
            .get_value(KEY_PERMISSION_RULES, scope_type, &scope_id)
            .await?
            .map(|value| value.version);
        let value = serde_json::to_value(&rules)
            .map_err(|error| PermissionRuleWriteError::Serialization(error.to_string()))?;
        self.service
            .set(ConfigWrite {
                config_key: KEY_PERMISSION_RULES.to_owned(),
                scope_type,
                scope_id,
                value,
                expected_version: version,
                actor: "approval".to_owned(),
                reason: Some("用户审批记忆：允许工具".to_owned()),
            })
            .await?;
        Ok(())
    }
}

impl PermissionRuleWriter for ConfigPermissionRuleWriter {
    fn append_approval_rule(
        &self,
        request: ApprovalRuleWriteRequest,
    ) -> PermissionRuleWriteFuture<'_, Result<(), PermissionRuleWriteError>> {
        Box::pin(async move {
            match self.append_once(&request).await {
                Err(PermissionRuleWriteError::Config(ConfigError::VersionConflict { .. })) => {
                    self.append_once(&request).await
                }
                result => result,
            }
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
