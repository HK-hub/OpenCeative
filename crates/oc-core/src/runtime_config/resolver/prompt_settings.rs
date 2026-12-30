//! 系统提示词身份/装配模板与用户提问配置解析。

use crate::config_system::{
    ConfigResolver, EffectiveScope, KEY_PROMPT_ASSEMBLY_CODE, KEY_PROMPT_IDENTITY_CODE,
    KEY_QUESTION_ENABLED, KEY_QUESTION_TIMEOUT_MS,
};
use crate::harness::prompts::{PromptIdentityType, PromptSettings, PromptSettingsError};
use crate::harness::question::{QUESTION_TIMEOUT_DISABLED_MS, QuestionSettings};
use crate::runtime_config::readers::{bool_value, invalid_value, string_value, u64_value};
use crate::runtime_config::types::RuntimeConfigError;

pub(super) async fn resolve_prompt_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<PromptSettings, RuntimeConfigError> {
    let mut identities = std::collections::BTreeMap::new();
    let mut assembly_templates = std::collections::BTreeMap::new();
    for identity in PromptIdentityType::ALL {
        identities.insert(
            identity.id().to_owned(),
            string_value(resolver, identity.identity_key(), scope).await?,
        );
        assembly_templates.insert(
            identity.id().to_owned(),
            string_value(resolver, identity.assembly_key(), scope).await?,
        );
    }
    let settings = PromptSettings {
        identities,
        assembly_templates,
    };
    if let Err(error) = settings.validate() {
        return Err(invalid_value(prompt_error_key(&error), error.to_string()));
    }
    Ok(settings)
}

pub(super) async fn resolve_question_settings(
    resolver: &dyn ConfigResolver,
    scope: &EffectiveScope,
) -> Result<QuestionSettings, RuntimeConfigError> {
    let raw_timeout = u64_value(resolver, KEY_QUESTION_TIMEOUT_MS, scope).await?;
    let timeout_ms = (raw_timeout != QUESTION_TIMEOUT_DISABLED_MS).then_some(raw_timeout);
    let settings = QuestionSettings {
        enabled: bool_value(resolver, KEY_QUESTION_ENABLED, scope).await?,
        timeout_ms,
    };
    settings
        .validate()
        .map_err(|error| invalid_value(KEY_QUESTION_TIMEOUT_MS, error.to_string()))?;
    Ok(settings)
}

fn prompt_error_key(error: &PromptSettingsError) -> &'static str {
    match error {
        PromptSettingsError::InvalidIdentity { mode } => PromptIdentityType::parse(mode)
            .map_or(KEY_PROMPT_IDENTITY_CODE, PromptIdentityType::identity_key),
        PromptSettingsError::InvalidTemplate { mode, .. } => PromptIdentityType::parse(mode)
            .map_or(KEY_PROMPT_ASSEMBLY_CODE, PromptIdentityType::assembly_key),
    }
}
