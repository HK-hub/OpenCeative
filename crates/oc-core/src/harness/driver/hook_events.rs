//! 驱动层 Hook 事件分发辅助：统一作用域构造、观察/注入分发与阻断映射。

use std::path::Path;

use oc_protocol::Session;

use crate::harness::error::HarnessError;
use crate::harness::hooks::CwdPayload;
use crate::harness::hooks::{HookContext, HookEvent, HookOutcome, HookPayload, HookScope};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const CWD_CHANGE_REASON_TURN_OVERRIDE: &str = "turn_cwd_override";

impl StateMachineAgentLoop {
    /// 基于当前 LoopState 构造 Hook 作用域（含模型、Provider、协议、模式与画像）。
    pub(super) fn hook_scope(&self, state: &LoopState<'_>) -> HookScope {
        let scope = HookScope::with_cwd(
            &state.session.id,
            state.meta.run_id,
            state.meta.turn_id,
            &state.cwd,
        )
        .with_mode(state.session.mode.clone());
        let scope = match &state.session.agent_profile {
            Some(profile) => scope.with_agent_profile(profile.clone()),
            None => scope,
        };
        let scope = match state.effective_model() {
            "" => scope,
            model => scope.with_model(model.to_owned()),
        };
        self.complete_scope(scope)
    }

    /// 基于会话、turn 元数据与工作目录构造 Hook 作用域。
    pub(super) fn hook_scope_for_turn(
        &self,
        session: &Session,
        meta: TurnMeta<'_>,
        cwd: &Path,
        model: &str,
    ) -> HookScope {
        let scope = HookScope::with_cwd(&session.id, meta.run_id, meta.turn_id, cwd)
            .with_mode(session.mode.clone());
        let scope = match &session.agent_profile {
            Some(profile) => scope.with_agent_profile(profile.clone()),
            None => scope,
        };
        let scope = if model.is_empty() {
            scope
        } else {
            scope.with_model(model.to_owned())
        };
        self.complete_scope(scope)
    }

    fn complete_scope(&self, scope: HookScope) -> HookScope {
        let (provider, protocol) = self.provider_identity();
        let scope = match provider {
            Some(provider) => scope.with_provider(provider),
            None => scope,
        };
        match protocol {
            Some(protocol) => scope.with_protocol(protocol),
            None => scope,
        }
    }

    /// 当前 Provider 的名称与协议标识。
    pub(super) fn provider_identity(&self) -> (Option<String>, Option<String>) {
        let name = self.provider.provider_name();
        let provider = (!name.is_empty()).then(|| name.to_owned());
        let protocol = self
            .provider
            .protocol()
            .map(|protocol| protocol.as_str().to_owned());
        (provider, protocol)
    }

    /// 观察型分发：不修改 LoopState 的 Hook 上下文。
    pub(super) async fn observe_hook(
        &self,
        scope: HookScope,
        event: HookEvent,
        payload: HookPayload,
    ) -> HookOutcome {
        self.hooks
            .evaluate_async(&HookContext::new(event, scope, payload))
            .await
    }

    /// 注入型分发：把返回值中的附加上下文合并进当前 turn 的 Hook 上下文。
    pub(super) async fn inject_hook(
        &self,
        state: &mut LoopState<'_>,
        event: HookEvent,
        payload: HookPayload,
    ) -> HookOutcome {
        let scope = self.hook_scope(state);
        let outcome = self.observe_hook(scope, event, payload).await;
        push_hook_context(state, outcome.additional_context());
        outcome
    }

    /// 当 turn 工作目录与会话工作目录不同时触发 `CwdChanged` 并返回注入上下文。
    pub(super) async fn observe_cwd_changed(
        &self,
        session: &Session,
        meta: TurnMeta<'_>,
        cwd: &Path,
        model: &str,
    ) -> Vec<String> {
        let current = cwd.to_string_lossy();
        if session.cwd == current {
            return Vec::new();
        }
        let scope = self.hook_scope_for_turn(session, meta, cwd, model);
        let payload = HookPayload::Cwd(CwdPayload {
            previous_cwd: session.cwd.clone(),
            reason: CWD_CHANGE_REASON_TURN_OVERRIDE.to_owned(),
        });
        let outcome = self
            .observe_hook(scope, HookEvent::CwdChanged, payload)
            .await;
        outcome.additional_context().to_vec()
    }
}

/// 将非空附加上下文去重追加到 turn 的 Hook 上下文列表。
pub(super) fn push_hook_context(state: &mut LoopState<'_>, contexts: &[String]) {
    for context in contexts {
        let trimmed = context.trim();
        if trimmed.is_empty() {
            continue;
        }
        if !state
            .hook_context
            .iter()
            .any(|existing| existing == trimmed)
        {
            state.hook_context.push(trimmed.to_owned());
        }
    }
}

/// 将阻断结果映射为 `HarnessError::HookBlocked`。
pub(super) fn hook_blocked(event: HookEvent, outcome: &HookOutcome) -> Option<HarnessError> {
    outcome
        .block_reason()
        .map(|reason| HarnessError::HookBlocked {
            event: event.as_str(),
            reason: reason.to_owned(),
        })
}
