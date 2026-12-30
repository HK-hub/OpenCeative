//! 默认子代理模型解析器：请求 > 画像 > 父当前策略 > 父作用域默认模型。

use std::sync::Arc;

use oc_protocol::Session;

use crate::harness::model_policy::{ModelExecutionPolicy, ModelSelectionSource, validate_model};
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::SettingsProvider;

use super::super::ports::SubagentFuture;
use super::super::types::{SubagentError, SubagentProfile, SubagentRequest};
use super::SubagentModelResolver;

/// 父感知默认解析器。
pub struct ParentAwareSubagentModelResolver {
    scope_resolver: Arc<dyn SessionSettingsResolver>,
    settings: Arc<dyn SettingsProvider>,
}

impl ParentAwareSubagentModelResolver {
    /// 注入会话作用域解析器与设置提供者。
    pub fn new(
        scope_resolver: Arc<dyn SessionSettingsResolver>,
        settings: Arc<dyn SettingsProvider>,
    ) -> Self {
        Self {
            scope_resolver,
            settings,
        }
    }
}

impl SubagentModelResolver for ParentAwareSubagentModelResolver {
    fn resolve<'a>(
        &'a self,
        request: &'a SubagentRequest,
        profile: &'a SubagentProfile,
        parent: &'a Session,
    ) -> SubagentFuture<'a, Result<ModelExecutionPolicy, SubagentError>> {
        Box::pin(async move {
            if let Some(model) = &request.model {
                return explicit_policy(model, ModelSelectionSource::Request, parent);
            }
            if let Some(model) = &profile.model {
                return explicit_policy(model, ModelSelectionSource::Profile, parent);
            }
            if let Some(parent_policy) = &request.parent_policy {
                let parent_model = validate_model(parent_policy.model.clone())
                    .map_err(|reason| model_resolution_error(parent, reason))?;
                return ModelExecutionPolicy::inherited(
                    parent_model.clone(),
                    Some(parent_model),
                    parent_policy.allow_model_fallback,
                    parent_policy.allow_skill_model_override,
                )
                .map_err(|reason| model_resolution_error(parent, reason));
            }
            self.resolve_from_scope(parent).await
        })
    }
}

impl ParentAwareSubagentModelResolver {
    async fn resolve_from_scope(
        &self,
        parent: &Session,
    ) -> Result<ModelExecutionPolicy, SubagentError> {
        let resolved = self
            .scope_resolver
            .resolve(parent, self.settings.snapshot())
            .await
            .map_err(|error| {
                model_resolution_error(parent, format!("父会话设置解析失败：{error}"))
            })?;
        let model = validate_model(resolved.settings.default_model.clone())
            .map_err(|reason| model_resolution_error(parent, reason))?;
        ModelExecutionPolicy::inherited(model.clone(), Some(model), true, true)
            .map_err(|reason| model_resolution_error(parent, reason))
    }
}

fn explicit_policy(
    raw: &str,
    source: ModelSelectionSource,
    parent: &Session,
) -> Result<ModelExecutionPolicy, SubagentError> {
    let model = match source {
        ModelSelectionSource::Request => {
            validate_model(raw.to_owned()).map_err(SubagentError::InvalidRequest)?
        }
        _ => validate_model(raw.to_owned())
            .map_err(|reason| model_resolution_error(parent, reason))?,
    };
    ModelExecutionPolicy::explicit(model, source)
        .map_err(|reason| model_resolution_error(parent, reason))
}

fn model_resolution_error(parent: &Session, reason: String) -> SubagentError {
    SubagentError::ModelResolution {
        session_id: parent.id.clone(),
        reason,
    }
}
