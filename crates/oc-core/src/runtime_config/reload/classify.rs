//! 热重载/重启边界分类：比较上一代基线与新解析结果。

use crate::harness::mcp::McpServerConfig;
use crate::harness::settings::HarnessSettings;
use crate::runtime_config::RuntimeConfig;

use super::types::RestartRequirements;

/// 上一次成功解析的重启相关基线。
#[derive(Debug, Clone)]
pub(crate) struct ReloadBaseline {
    provider: Option<ProviderFingerprint>,
    mcp_servers: Option<Vec<McpServerConfig>>,
    settings: HarnessSettings,
}

impl ReloadBaseline {
    /// 仅能从当前设置推断的重启基线（Provider/MCP 列表待首次解析后确定）。
    pub(crate) fn from_settings(settings: &HarnessSettings) -> Self {
        Self {
            provider: None,
            mcp_servers: None,
            settings: settings.clone(),
        }
    }

    /// 以启动期完整运行时配置建立准确基线（CLI 启动路径使用）。
    pub(crate) fn from_runtime(runtime: &RuntimeConfig) -> Self {
        Self {
            provider: Some(ProviderFingerprint::from_runtime(runtime)),
            mcp_servers: Some(runtime.mcp_servers.clone()),
            settings: runtime.settings.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ProviderFingerprint {
    protocol: crate::harness::provider::ProviderProtocol,
    openai_base_url: String,
    anthropic_base_url: String,
    openai_credential_ref: Option<String>,
    anthropic_credential_ref: Option<String>,
    resilience: crate::harness::provider::ProviderResilienceSettings,
}

impl ProviderFingerprint {
    fn from_runtime(runtime: &RuntimeConfig) -> Self {
        Self {
            protocol: runtime.provider_protocol,
            openai_base_url: runtime.openai_base_url.clone(),
            anthropic_base_url: runtime.anthropic_base_url.clone(),
            openai_credential_ref: runtime.openai_credential_ref.clone(),
            anthropic_credential_ref: runtime.anthropic_credential_ref.clone(),
            resilience: runtime.provider_resilience.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RegistrationToggles {
    subagent: bool,
    cron: bool,
    team: bool,
    worktree: bool,
    skills: bool,
}

impl RegistrationToggles {
    fn from_settings(settings: &HarnessSettings) -> Self {
        Self {
            subagent: settings.subagent.enabled,
            cron: settings.cron.enabled,
            team: settings.team.enabled,
            worktree: settings.worktree.enabled,
            skills: settings.skills.enabled,
        }
    }
}

/// 计算相对启动基线的重启项；首次缺少 Provider/MCP 基线时只记录不误报。
///
/// 除首次补齐缺失的 Provider/MCP 列表外，`startup.settings` 保持首次创建时的
/// 值不变：需重启项是“当前配置 vs 正在运行实例的启动基线”的持久差异，不能
/// 因为后续无关重载而消失。
pub(crate) fn classify_restart(
    startup: &ReloadBaseline,
    resolved: &RuntimeConfig,
    effective_settings: &HarnessSettings,
) -> (RestartRequirements, ReloadBaseline) {
    let next_provider = ProviderFingerprint::from_runtime(resolved);
    let (provider, provider_baseline) = match &startup.provider {
        Some(previous) => (previous != &next_provider, Some(previous.clone())),
        None => (false, Some(next_provider)),
    };
    let mcp = resolved.settings.mcp != startup.settings.mcp
        || startup
            .mcp_servers
            .as_ref()
            .is_some_and(|servers| servers != &resolved.mcp_servers);
    let requirements = RestartRequirements {
        provider,
        mcp,
        outbox: resolved.settings.outbox != startup.settings.outbox,
        tool_registration: RegistrationToggles::from_settings(effective_settings)
            != RegistrationToggles::from_settings(&startup.settings),
        subagent_concurrency: effective_settings.subagent.max_concurrent
            != startup.settings.subagent.max_concurrent,
        telemetry: resolved.settings.telemetry != startup.settings.telemetry,
    };
    let baseline = ReloadBaseline {
        provider: provider_baseline,
        mcp_servers: startup
            .mcp_servers
            .clone()
            .or_else(|| Some(resolved.mcp_servers.clone())),
        settings: startup.settings.clone(),
    };
    (requirements, baseline)
}
