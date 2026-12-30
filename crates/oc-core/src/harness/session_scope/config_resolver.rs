//! 配置驱动的会话作用域解析器：项目 < 模式 < Agent Profile < 会话。

use std::sync::Arc;

use oc_protocol::Session;

use crate::config_system::{ConfigResolver, EffectiveScope};
use crate::harness::agent::AgentRegistry;
use crate::harness::error::HarnessError;
use crate::harness::mode::ModeRegistry;
use crate::harness::prompts::DEFAULT_PROMPT_TEMPLATE;
use crate::harness::settings::HarnessSettings;
use crate::runtime_config::RuntimeConfig;

use super::overlay::overlay_explicit;
use super::ports::{ResolvedSessionScope, SessionScopeFuture, SessionSettingsResolver};

/// 基于配置中心与模式/画像注册表的会话作用域解析器。
pub struct ConfigScopeResolver {
    config: Arc<dyn ConfigResolver>,
    modes: Arc<ModeRegistry>,
    agents: Arc<AgentRegistry>,
}

impl ConfigScopeResolver {
    /// 注入配置解析器与模式/画像注册表。
    pub fn new(
        config: Arc<dyn ConfigResolver>,
        modes: Arc<ModeRegistry>,
        agents: Arc<AgentRegistry>,
    ) -> Self {
        Self {
            config,
            modes,
            agents,
        }
    }
}

impl SessionSettingsResolver for ConfigScopeResolver {
    fn resolve<'a>(
        &'a self,
        session: &'a Session,
        base: Arc<HarnessSettings>,
    ) -> SessionScopeFuture<'a, Result<ResolvedSessionScope, HarnessError>> {
        Box::pin(async move { self.resolve_inner(session, base).await })
    }
}

impl ConfigScopeResolver {
    async fn resolve_inner(
        &self,
        session: &Session,
        base: Arc<HarnessSettings>,
    ) -> Result<ResolvedSessionScope, HarnessError> {
        let mode = self
            .modes
            .get(&session.mode)
            .ok_or_else(|| HarnessError::InvalidMode(session.mode.clone()))?;
        let profile_id = session
            .agent_profile
            .as_deref()
            .unwrap_or(&mode.default_agent_profile);
        let profile = self
            .agents
            .profile(profile_id)
            .ok_or_else(|| HarnessError::InvalidAgentProfile(profile_id.to_owned()))?;
        let scope = EffectiveScope {
            project_id: Some(session.project_id.clone()),
            mode: Some(session.mode.clone()),
            agent_profile: session.agent_profile.clone(),
            session_id: Some(session.id.clone()),
        };
        let runtime = RuntimeConfig::resolve(self.config.as_ref(), &scope)
            .await
            .map_err(|error| HarnessError::Internal(format!("解析会话配置失败：{error}")))?;
        let mut settings = base.as_ref().clone();
        overlay_explicit(&mut settings, &runtime.settings)?;
        if settings.prompt_template == DEFAULT_PROMPT_TEMPLATE
            && mode.prompt_template != DEFAULT_PROMPT_TEMPLATE
        {
            settings.prompt_template = mode.prompt_template.clone();
        }
        if let Some(prompt) = &profile.system_prompt {
            settings.prompt_override = Some(prompt.clone());
        }
        settings.validate()?;
        Ok(ResolvedSessionScope {
            settings: Arc::new(settings),
            allowed_tools: intersect_tools(
                mode.allowed_tools.clone(),
                profile.allowed_tools.clone(),
            ),
        })
    }
}

fn intersect_tools(mode: Option<Vec<String>>, profile: Option<Vec<String>>) -> Option<Vec<String>> {
    match (mode, profile) {
        (None, allowed) | (allowed, None) => allowed,
        (Some(mode), Some(profile)) => Some(
            mode.into_iter()
                .filter(|name| profile.contains(name))
                .collect(),
        ),
    }
}
