//! 子代理子循环构建：提示词渲染、工具白名单裁剪、预算收敛与运行结果归一化。

use std::sync::Arc;

use oc_agent::LoopStrategy;
use oc_protocol::{TurnResultStatus, tools as tool_names};
use tokio::sync::watch;

use crate::harness::agent::{Agent, AgentBuildContext, AgentDefinition, AgentKind, ReActAgent};
use crate::harness::approval::ApprovalGateway;
use crate::harness::driver::{AgentLoop, LoopRequest};
use crate::harness::error::HarnessError;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::prompts::{PromptCategory, PromptTemplate, PromptVariables, compose};
use crate::harness::provider::{ProviderError, ProviderErrorKind};
use crate::harness::settings::{SettingsProvider, TransformedSettings};

use super::runtime::SubagentRuntime;
use super::types::SubagentProfile;

const DELEGATION_FORBIDDEN_NOTE: &str =
    "\n\n## 委派限制\n- 你不能再委派子代理；请自行完成任务，不要调用或尝试调用 subagent 工具。\n";
const DELEGATION_ALLOWED_NOTE: &str = "\n\n## 委派限制\n- 如确有独立、可分解的子任务需要委派，可调用 subagent；不要重复委派或把本任务推诿给子代理。\n";
const CHILD_CANCELLED_ERROR: &str = "子代理已取消";

/// 子循环运行结果（成功、取消、失败统一表示）。
pub(crate) struct ChildRunOutcome {
    pub(crate) run_id: String,
    pub(crate) turn_id: String,
    pub(crate) final_response: Option<String>,
    pub(crate) model_calls: u32,
    pub(crate) error: Option<String>,
    pub(crate) cancelled: bool,
    pub(crate) model_failure_code: Option<String>,
}

/// 计算子代理可用工具：按 profile 白名单裁剪，不能继续委派时移除全部 `subagent*` 工具。
pub(crate) fn effective_allowed_tools(
    profile: &SubagentProfile,
    can_delegate: bool,
    all_tool_names: &[String],
) -> Option<Vec<String>> {
    if can_delegate {
        return profile.allowed_tools.clone();
    }
    match &profile.allowed_tools {
        Some(allowed) => Some(
            allowed
                .iter()
                .filter(|name| !is_delegation_tool(name))
                .cloned()
                .collect(),
        ),
        None => Some(
            all_tool_names
                .iter()
                .filter(|name| !is_delegation_tool(name))
                .cloned()
                .collect(),
        ),
    }
}

fn is_delegation_tool(name: &str) -> bool {
    matches!(
        name,
        tool_names::ASK_USER_QUESTION
            | tool_names::SUBAGENT
            | tool_names::SUBAGENT_LIST
            | tool_names::SUBAGENT_WAIT
            | tool_names::SUBAGENT_KILL
            | tool_names::SPAWN_TEAMMATE
            | tool_names::SEND_MESSAGE
            | tool_names::CHECK_INBOX
            | tool_names::TEAM_LIST
            | tool_names::SHUTDOWN_TEAMMATE
            | tool_names::SHUTDOWN_RESPONSE
            | tool_names::SUBMIT_PLAN
            | tool_names::PLAN_APPROVAL_RESPONSE
            | tool_names::CREATE_WORKTREE
            | tool_names::REMOVE_WORKTREE
            | tool_names::KEEP_WORKTREE
    )
}

/// 渲染子代理系统提示词：类型模板 + 变量替换 + 身份区块 + 委派限制说明。
pub(crate) fn render_prompt(
    profile: &SubagentProfile,
    cwd: &str,
    identity: &str,
    can_delegate: bool,
) -> String {
    let template = PromptTemplate {
        id: format!("subagent:{}", profile.name),
        name: profile.name.clone(),
        description: profile.description.clone(),
        category: PromptCategory::General,
        body: profile.prompt_template.clone(),
    };
    let variables = PromptVariables {
        workspace: cwd.to_owned(),
        platform: PromptVariables::detect_platform().to_owned(),
        identity: identity.to_owned(),
        date: PromptVariables::today_utc(),
    };
    let mut prompt = compose(&template, &variables);
    prompt.push_str(if can_delegate {
        DELEGATION_ALLOWED_NOTE
    } else {
        DELEGATION_FORBIDDEN_NOTE
    });
    prompt
}

/// 构造子代理实时设置视图：预算收敛与提示词清理在每次读取时重算。
pub(crate) fn child_settings_provider(
    base: Arc<dyn SettingsProvider>,
    profile: &SubagentProfile,
    model_policy: &ModelExecutionPolicy,
) -> Arc<dyn SettingsProvider> {
    let max_model_calls = profile.max_model_calls;
    let model = model_policy.model.clone();
    Arc::new(TransformedSettings::new(base, move |settings| {
        settings.default_model = model.clone();
        let cap = max_model_calls.unwrap_or(settings.subagent.max_model_calls);
        settings.agent.max_model_calls = settings.agent.max_model_calls.min(cap).max(1);
        settings.prompt_override = None;
    }))
}

/// 子代理循环装配参数。
pub(crate) struct ChildLoopParts<'a> {
    pub(crate) runtime: &'a SubagentRuntime,
    pub(crate) profile: &'a SubagentProfile,
    pub(crate) prompt: String,
    pub(crate) allowed_tools: Option<Vec<String>>,
    pub(crate) settings: Arc<dyn SettingsProvider>,
    pub(crate) approvals: Arc<dyn ApprovalGateway>,
}

/// 构建子代理循环：复用 `ReActAgent` + `ScopedToolRegistry`，替换提示词与工具白名单。
pub(crate) fn build_child_loop(parts: ChildLoopParts<'_>) -> Arc<dyn AgentLoop> {
    let ChildLoopParts {
        runtime,
        profile,
        prompt,
        allowed_tools,
        settings,
        approvals,
    } = parts;
    let definition = AgentDefinition {
        id: format!("subagent:{}", profile.name),
        kind: AgentKind::ReAct,
        name: profile.name.clone(),
        description: profile.description.clone(),
        strategy: LoopStrategy::ReAct,
        system_prompt: Some(prompt),
        allowed_tools,
    };
    let context = AgentBuildContext {
        repositories: runtime.repositories.clone(),
        provider: Arc::clone(&runtime.provider),
        tools: Arc::clone(&runtime.tools),
        policy: Arc::clone(&runtime.policy),
        approvals,
        settings,
        hooks: Arc::clone(&runtime.hooks),
        runtime: Arc::clone(&runtime.loop_runtime),
    };
    ReActAgent::new(definition, context).build_loop()
}

/// 运行子循环并归一化成功/取消/失败结果。
pub(crate) async fn run_child(
    loop_impl: &Arc<dyn AgentLoop>,
    session_id: &str,
    prompt: String,
    cancel: watch::Receiver<bool>,
    model_policy: ModelExecutionPolicy,
) -> ChildRunOutcome {
    let request = LoopRequest {
        session_id: session_id.to_owned(),
        prompt,
        cwd_override: None,
        model_policy: Some(model_policy),
    };
    match loop_impl.run(request, cancel).await {
        Ok(result) => {
            let cancelled = result.status == TurnResultStatus::Cancelled;
            ChildRunOutcome {
                run_id: result.run_id,
                turn_id: result.turn_id,
                final_response: (!cancelled).then_some(result.final_response),
                model_calls: result.model_calls,
                error: cancelled.then(|| CHILD_CANCELLED_ERROR.to_owned()),
                cancelled,
                model_failure_code: None,
            }
        }
        Err(HarnessError::Cancelled) => cancelled_outcome(),
        Err(error) => failed_outcome(&error),
    }
}

fn cancelled_outcome() -> ChildRunOutcome {
    ChildRunOutcome {
        run_id: String::new(),
        turn_id: String::new(),
        final_response: None,
        model_calls: 0,
        error: Some(CHILD_CANCELLED_ERROR.to_owned()),
        cancelled: true,
        model_failure_code: None,
    }
}

fn failed_outcome(error: &HarnessError) -> ChildRunOutcome {
    match error {
        HarnessError::Provider(provider_error) => provider_outcome(provider_error),
        _ => ChildRunOutcome {
            run_id: String::new(),
            turn_id: String::new(),
            final_response: None,
            model_calls: 0,
            error: Some(error.to_string()),
            cancelled: false,
            model_failure_code: None,
        },
    }
}

fn provider_outcome(error: &ProviderError) -> ChildRunOutcome {
    let code = provider_failure_code(error);
    ChildRunOutcome {
        run_id: String::new(),
        turn_id: String::new(),
        final_response: None,
        model_calls: 0,
        error: Some(match code {
            Some(code) => format!("模型调用失败（{code}）"),
            None => error.to_string(),
        }),
        cancelled: false,
        model_failure_code: code.map(str::to_owned),
    }
}

fn provider_failure_code(error: &ProviderError) -> Option<&'static str> {
    match error.kind() {
        ProviderErrorKind::Auth => Some("auth"),
        ProviderErrorKind::UsageLimited => Some("usage_limited"),
        ProviderErrorKind::InvalidRequest => Some("invalid_request"),
        ProviderErrorKind::Overloaded => Some("overloaded"),
        ProviderErrorKind::RateLimited => Some("rate_limited"),
        ProviderErrorKind::CircuitOpen => Some("circuit_open"),
        ProviderErrorKind::NotConfigured => Some("not_configured"),
        ProviderErrorKind::Cancelled
        | ProviderErrorKind::Timeout
        | ProviderErrorKind::StreamAborted
        | ProviderErrorKind::Transient
        | ProviderErrorKind::ContextOverflow
        | ProviderErrorKind::Protocol
        | ProviderErrorKind::Cassette => None,
    }
}
