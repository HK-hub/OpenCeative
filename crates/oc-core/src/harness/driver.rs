//! Agent Driver：驱动纯 `AgentRun` 状态机完成模型/工具/审批闭环。
//!
//! Driver 拥有唯一 IO 编排权：读取消息历史、调用 Provider、执行工具、
//! 请求审批、把工具结果写回消息并追加事件。状态机本身不执行任何 IO。

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use oc_agent::{AgentRun, AgentRunConfig, AgentRunError, AgentSettingsError, ToolResult};
use oc_protocol::{
    AgentRunStep, ApprovalDecision, ApprovalRisk, EventKind, MessageRole, ToolCallSpec, ToolTicket,
    TurnResultStatus, TurnStartResult,
};
use ring::digest::{SHA256, digest};
use serde_json::Value;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::harness::approval::{ApprovalError, ApprovalGateway, ApprovalPrompt};
use crate::harness::compaction::{build_chat_messages, compact_session, needs_compaction};
use crate::harness::policy::{PolicyAction, PolicyEngine};
use crate::harness::provider::{ChatProvider, ChatRequest, ProviderError, ProviderToolCall};
use crate::harness::settings::{HarnessSettings, HarnessSettingsError};
use crate::harness::tools::{ToolContext, ToolError, ToolOutput, ToolRegistry};
use crate::store::{Store, StoreError, now_ms};

const STATUS_OK: &str = "ok";
const STATUS_ERROR: &str = "error";
const STATUS_DENIED: &str = "denied";
const STATUS_REJECTED: &str = "rejected";
const STATUS_UNKNOWN_TOOL: &str = "unknown_tool";
const STATUS_INVALID_ARGUMENTS: &str = "invalid_arguments";
const APPROVAL_DECISION_ALLOW: &str = "allow";
const APPROVAL_DECISION_DENY: &str = "deny";
const RISK_LOW: &str = "low";
const RISK_MEDIUM: &str = "medium";
const RISK_HIGH: &str = "high";
const APPROVAL_SUMMARY_LIMIT: usize = 300;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const REJECTED_BY_USER: &str = "用户拒绝了该工具调用。";
const DENIED_BY_POLICY: &str = "策略禁止该工具调用。";
const UNKNOWN_TOOL_PREFIX: &str = "未知工具：";
const INVALID_ARGUMENTS_PREFIX: &str = "工具参数不是合法 JSON：";
const TOOL_FAILED_PREFIX: &str = "工具执行失败：";
const MISSING_PROVIDER_CALL: &str = "工具 ticket 缺少对应的 Provider 调用";

/// Harness 执行错误。
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// 存储操作失败。
    #[error("存储错误：{0}")]
    Store(#[from] StoreError),
    /// Agent 状态机拒绝迁移或预算耗尽。
    #[error("Agent 状态机错误：{0}")]
    Agent(#[from] AgentRunError),
    /// AgentSettings 校验失败。
    #[error("Agent 设置错误：{0}")]
    AgentSettings(#[from] AgentSettingsError),
    /// HarnessSettings 校验失败。
    #[error("Harness 设置错误：{0}")]
    Settings(#[from] HarnessSettingsError),
    /// Provider 尚未配置。
    #[error("尚未配置可用的模型 Provider")]
    ProviderNotConfigured,
    /// Provider 调用或协议解析失败。
    #[error("Provider 错误：{0}")]
    Provider(#[from] ProviderError),
    /// 审批等待失败。
    #[error("审批错误：{0}")]
    Approval(#[from] ApprovalError),
    /// 工具上下文初始化失败。
    #[error("工具上下文错误：{0}")]
    ToolSetup(String),
    /// 模型返回了空文本且没有工具调用。
    #[error("模型返回空响应")]
    EmptyModelResponse,
    /// 上下文压缩失败。
    #[error("上下文压缩失败：{0}")]
    Compaction(&'static str),
    /// 会话已有运行中的 turn。
    #[error("会话已有运行中的 turn")]
    ActiveTurnExists,
    /// 当前 turn 已收到取消信号。
    #[error("turn 已取消")]
    Cancelled,
    /// 内部不变量或映射失败。
    #[error("内部错误：{0}")]
    Internal(&'static str),
}

impl HarnessError {
    pub(crate) fn failure_code(&self) -> &'static str {
        match self {
            Self::Store(_) => "store_error",
            Self::Agent(AgentRunError::StepBudgetExhausted { .. }) => "step_budget_exhausted",
            Self::Agent(_) => "agent_error",
            Self::AgentSettings(_) => "agent_settings_error",
            Self::Settings(_) => "harness_settings_error",
            Self::ProviderNotConfigured => "provider_not_configured",
            Self::Provider(ProviderError::NotConfigured) => "provider_not_configured",
            Self::Provider(ProviderError::Cancelled) => "provider_cancelled",
            Self::Provider(_) => "provider_error",
            Self::Approval(ApprovalError::Cancelled) => "approval_cancelled",
            Self::Approval(_) => "approval_error",
            Self::ToolSetup(_) => "tool_setup_error",
            Self::EmptyModelResponse => "empty_model_response",
            Self::Compaction(_) => "compaction_error",
            Self::ActiveTurnExists => "active_turn_exists",
            Self::Cancelled => "cancelled",
            Self::Internal(_) => "internal_error",
        }
    }
}

/// 管理每个会话至多一个运行中 turn 的注册表。
#[derive(Debug, Default)]
pub struct TurnRegistry {
    active: Mutex<HashMap<String, watch::Sender<bool>>>,
}

impl TurnRegistry {
    /// 创建空 turn 注册表。
    pub fn new() -> Self {
        Self::default()
    }

    /// 尝试为会话登记一个 turn；已有运行中 turn 时返回 `ActiveTurnExists`。
    pub fn try_start(
        self: &Arc<Self>,
        session_id: &str,
    ) -> Result<(watch::Receiver<bool>, TurnGuard), HarnessError> {
        let mut active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active.contains_key(session_id) {
            return Err(HarnessError::ActiveTurnExists);
        }
        let (cancel_tx, cancel_rx) = watch::channel(false);
        active.insert(session_id.to_owned(), cancel_tx);
        drop(active);
        Ok((
            cancel_rx,
            TurnGuard {
                registry: Arc::clone(self),
                session_id: session_id.to_owned(),
            },
        ))
    }

    /// 向运行中的 turn 发送取消信号；没有运行中 turn 时返回 `false`。
    pub fn cancel(&self, session_id: &str) -> bool {
        let active = self
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match active.get(session_id) {
            Some(cancel_tx) => {
                let _ = cancel_tx.send(true);
                true
            }
            None => false,
        }
    }
}

/// 活动 turn 的 RAII 守卫；析构时从注册表移除会话条目。
pub struct TurnGuard {
    registry: Arc<TurnRegistry>,
    session_id: String,
}

impl Drop for TurnGuard {
    fn drop(&mut self) {
        let mut active = self
            .registry
            .active
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active.remove(&self.session_id);
    }
}

/// 驱动 `AgentRun` 完成一次完整 turn 的执行器。
#[derive(Clone)]
pub struct AgentDriver {
    store: Store,
    provider: Arc<dyn ChatProvider>,
    tools: Arc<ToolRegistry>,
    policy: Arc<PolicyEngine>,
    approvals: Arc<dyn ApprovalGateway>,
    settings: Arc<HarnessSettings>,
}

impl AgentDriver {
    /// 创建 Driver；所有依赖均通过端口注入，便于用 Mock 测试。
    pub fn new(
        store: Store,
        provider: Arc<dyn ChatProvider>,
        tools: Arc<ToolRegistry>,
        policy: Arc<PolicyEngine>,
        approvals: Arc<dyn ApprovalGateway>,
        settings: Arc<HarnessSettings>,
    ) -> Self {
        Self {
            store,
            provider,
            tools,
            policy,
            approvals,
            settings,
        }
    }

    /// 执行一轮对话：用户输入 → 模型 → 工具/审批 → 模型 → 最终答复。
    ///
    /// 所有消息、工具结果与生命周期事件都会持久化；取消时返回
    /// `TurnResultStatus::Cancelled`，错误时追加 `TurnFailed` 事件并返回错误。
    pub async fn run_turn(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.settings.validate()?;
        let session = self
            .store
            .get_session(session_id)
            .await?
            .ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
        let run_id = uuid::Uuid::new_v4().to_string();
        let turn_id = uuid::Uuid::new_v4().to_string();
        let config =
            AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &self.settings.agent)?;
        let mut run = AgentRun::new(config);

        self.store
            .append_message(session_id, MessageRole::User, prompt, Vec::new(), None)
            .await?;
        self.append_event(
            session_id,
            EventKind::TurnStarted,
            payload(&[
                (event_payload::RUN_ID, Value::String(run_id.clone())),
                (event_payload::TURN_ID, Value::String(turn_id.clone())),
            ]),
        )
        .await?;

        let result = self
            .run_loop(
                session_id,
                &session.cwd,
                &run_id,
                &turn_id,
                &mut run,
                cancel,
            )
            .await;

        match result {
            Ok(outcome) => Ok(outcome),
            Err(HarnessError::Cancelled) => {
                let _ = run.cancel();
                self.append_event(
                    session_id,
                    EventKind::TurnCancelled,
                    payload(&[
                        (event_payload::RUN_ID, Value::String(run_id.clone())),
                        (event_payload::TURN_ID, Value::String(turn_id.clone())),
                        (event_payload::MODEL_CALLS, Value::from(run.model_calls())),
                    ]),
                )
                .await?;
                Ok(TurnStartResult {
                    run_id,
                    turn_id,
                    status: TurnResultStatus::Cancelled,
                    final_response: String::new(),
                    model_calls: run.model_calls(),
                })
            }
            Err(error) => {
                // 失败事件只记录稳定错误码，不把可能包含敏感内容的原始错误写入事件。
                let _ = self
                    .append_event(
                        session_id,
                        EventKind::TurnFailed,
                        payload(&[
                            (event_payload::RUN_ID, Value::String(run_id)),
                            (event_payload::TURN_ID, Value::String(turn_id)),
                            (
                                event_payload::REASON,
                                Value::String(error.failure_code().to_owned()),
                            ),
                            (event_payload::MODEL_CALLS, Value::from(run.model_calls())),
                        ]),
                    )
                    .await;
                Err(error)
            }
        }
    }

    async fn run_loop(
        &self,
        session_id: &str,
        cwd: &str,
        run_id: &str,
        turn_id: &str,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        let mut pending_tool_calls: Vec<ProviderToolCall> = Vec::new();

        loop {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            let step = run.next_step()?;
            match step {
                AgentRunStep::CallModel { .. } => {
                    let mut stored_messages = self.store.list_messages(session_id).await?;
                    let mut compaction = self.store.latest_compaction(session_id).await?;
                    let tools = self.tools.definitions();
                    if needs_compaction(
                        &self.settings,
                        &stored_messages,
                        compaction.as_ref(),
                        &tools,
                    ) && let Some(updated) = compact_session(
                        &self.store,
                        self.provider.as_ref(),
                        &self.settings,
                        session_id,
                        None,
                        cancel.clone(),
                    )
                    .await?
                    {
                        compaction = Some(updated);
                        stored_messages = self.store.list_messages(session_id).await?;
                    }
                    let request = ChatRequest {
                        model: self.settings.default_model.clone(),
                        messages: build_chat_messages(
                            &self.settings.system_prompt,
                            &stored_messages,
                            compaction.as_ref(),
                        ),
                        tools,
                    };
                    let response = match self.provider.complete(request, cancel.clone()).await {
                        Ok(response) => response,
                        Err(ProviderError::Cancelled) => return Err(HarnessError::Cancelled),
                        Err(error) => return Err(error.into()),
                    };

                    if response.tool_calls.is_empty() {
                        let content = response.content.unwrap_or_default();
                        if content.trim().is_empty() {
                            return Err(HarnessError::EmptyModelResponse);
                        }
                        self.store
                            .append_message(
                                session_id,
                                MessageRole::Assistant,
                                content.clone(),
                                Vec::new(),
                                None,
                            )
                            .await?;
                        self.append_event(
                            session_id,
                            EventKind::AssistantMessage,
                            payload(&[
                                (event_payload::RUN_ID, Value::String(run_id.to_owned())),
                                (event_payload::TURN_ID, Value::String(turn_id.to_owned())),
                                (event_payload::CONTENT, Value::String(content.clone())),
                            ]),
                        )
                        .await?;
                        run.record_model_response(Vec::new(), Some(content))?;
                        continue;
                    }

                    let call_specs = response
                        .tool_calls
                        .iter()
                        .map(|call| ToolCallSpec {
                            id: call.id.clone(),
                            name: call.name.clone(),
                            arguments: call.arguments.clone(),
                        })
                        .collect();
                    self.store
                        .append_message(
                            session_id,
                            MessageRole::Assistant,
                            response.content.unwrap_or_default(),
                            call_specs,
                            None,
                        )
                        .await?;

                    let mut tickets = Vec::with_capacity(response.tool_calls.len());
                    for (index, call) in response.tool_calls.iter().enumerate() {
                        let call_index = u32::try_from(index)
                            .map_err(|_| HarnessError::Internal("工具调用数量超过 u32 上限"))?;
                        tickets.push(ToolTicket {
                            id: uuid::Uuid::new_v4().to_string(),
                            run_id: run_id.to_owned(),
                            call_index,
                            tool_name: call.name.clone(),
                            arguments_digest: arguments_digest(&call.arguments),
                            issued_at_ms: now_ms(),
                        });
                    }
                    pending_tool_calls = response.tool_calls;
                    run.record_model_response(tickets, None)?;
                }
                AgentRunStep::CallTools { tickets } => {
                    for ticket in tickets {
                        if *cancel.borrow() {
                            return Err(HarnessError::Cancelled);
                        }
                        let call = pending_tool_calls
                            .get(ticket.call_index as usize)
                            .cloned()
                            .ok_or(HarnessError::Internal(MISSING_PROVIDER_CALL))?;
                        let output = self
                            .execute_tool_call(
                                session_id,
                                cwd,
                                run_id,
                                turn_id,
                                &call,
                                cancel.clone(),
                            )
                            .await?;
                        self.store
                            .append_message(
                                session_id,
                                MessageRole::Tool,
                                output.content.clone(),
                                Vec::new(),
                                Some(call.id.clone()),
                            )
                            .await?;
                        run.record_tool_result(ToolResult {
                            ticket_id: ticket.id,
                            output: output.content,
                            is_error: output.is_error,
                        })?;
                    }
                    pending_tool_calls.clear();
                }
                AgentRunStep::Done { final_response } => {
                    self.append_event(
                        session_id,
                        EventKind::TurnCompleted,
                        payload(&[
                            (event_payload::RUN_ID, Value::String(run_id.to_owned())),
                            (event_payload::TURN_ID, Value::String(turn_id.to_owned())),
                            (
                                event_payload::CONTENT,
                                Value::String(final_response.clone()),
                            ),
                            (event_payload::MODEL_CALLS, Value::from(run.model_calls())),
                        ]),
                    )
                    .await?;
                    return Ok(TurnStartResult {
                        run_id: run_id.to_owned(),
                        turn_id: turn_id.to_owned(),
                        status: TurnResultStatus::Completed,
                        final_response,
                        model_calls: run.model_calls(),
                    });
                }
            }
        }
    }

    async fn execute_tool_call(
        &self,
        session_id: &str,
        cwd: &str,
        run_id: &str,
        turn_id: &str,
        call: &ProviderToolCall,
        cancel: watch::Receiver<bool>,
    ) -> Result<ToolOutput, HarnessError> {
        let Some(tool) = self.tools.get(&call.name) else {
            let output = ToolOutput {
                content: format!("{UNKNOWN_TOOL_PREFIX}{}", call.name),
                is_error: true,
            };
            self.record_tool_event(
                session_id,
                EventKind::ToolCallCompleted,
                run_id,
                turn_id,
                &call.id,
                &call.name,
                STATUS_UNKNOWN_TOOL,
            )
            .await?;
            return Ok(output);
        };

        let arguments: Value = match serde_json::from_str(&call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                let output = ToolOutput {
                    content: format!("{INVALID_ARGUMENTS_PREFIX}{error}"),
                    is_error: true,
                };
                self.record_tool_event(
                    session_id,
                    EventKind::ToolCallCompleted,
                    run_id,
                    turn_id,
                    &call.id,
                    &call.name,
                    STATUS_INVALID_ARGUMENTS,
                )
                .await?;
                return Ok(output);
            }
        };

        let risk = tool.risk();
        let action = self.policy.decide(tool.name(), risk);
        if action == PolicyAction::Deny {
            self.record_tool_event(
                session_id,
                EventKind::ToolCallCompleted,
                run_id,
                turn_id,
                &call.id,
                &call.name,
                STATUS_DENIED,
            )
            .await?;
            return Ok(ToolOutput {
                content: DENIED_BY_POLICY.to_owned(),
                is_error: true,
            });
        }

        if action == PolicyAction::Ask {
            let approval_id = uuid::Uuid::new_v4().to_string();
            let summary = format!(
                "工具 {} 请求执行（风险 {}），参数：{}",
                tool.name(),
                risk_label(risk),
                truncate_chars(&call.arguments, APPROVAL_SUMMARY_LIMIT)
            );
            self.append_event(
                session_id,
                EventKind::ApprovalRequested,
                payload(&[
                    (event_payload::RUN_ID, Value::String(run_id.to_owned())),
                    (event_payload::TURN_ID, Value::String(turn_id.to_owned())),
                    (
                        event_payload::APPROVAL_ID,
                        Value::String(approval_id.clone()),
                    ),
                    (event_payload::TOOL_CALL_ID, Value::String(call.id.clone())),
                    (event_payload::TOOL_NAME, Value::String(call.name.clone())),
                    (
                        event_payload::RISK,
                        Value::String(risk_label(risk).to_owned()),
                    ),
                    (event_payload::SUMMARY, Value::String(summary.clone())),
                ]),
            )
            .await?;

            let decision = match self
                .approvals
                .request_approval(
                    ApprovalPrompt {
                        id: approval_id.clone(),
                        session_id: session_id.to_owned(),
                        run_id: run_id.to_owned(),
                        tool_call_id: call.id.clone(),
                        tool_name: call.name.clone(),
                        risk,
                        summary,
                    },
                    cancel.clone(),
                )
                .await
            {
                Ok(decision) => decision,
                Err(ApprovalError::Cancelled) => return Err(HarnessError::Cancelled),
                Err(error) => return Err(error.into()),
            };
            self.append_event(
                session_id,
                EventKind::ApprovalResolved,
                payload(&[
                    (event_payload::RUN_ID, Value::String(run_id.to_owned())),
                    (event_payload::TURN_ID, Value::String(turn_id.to_owned())),
                    (event_payload::APPROVAL_ID, Value::String(approval_id)),
                    (event_payload::TOOL_CALL_ID, Value::String(call.id.clone())),
                    (
                        event_payload::DECISION,
                        Value::String(decision_label(decision).to_owned()),
                    ),
                ]),
            )
            .await?;
            if decision == ApprovalDecision::Deny {
                self.record_tool_event(
                    session_id,
                    EventKind::ToolCallCompleted,
                    run_id,
                    turn_id,
                    &call.id,
                    &call.name,
                    STATUS_REJECTED,
                )
                .await?;
                return Ok(ToolOutput {
                    content: REJECTED_BY_USER.to_owned(),
                    is_error: true,
                });
            }
        }

        if *cancel.borrow() {
            return Err(HarnessError::Cancelled);
        }
        self.record_tool_event(
            session_id,
            EventKind::ToolCallStarted,
            run_id,
            turn_id,
            &call.id,
            &call.name,
            STATUS_OK,
        )
        .await?;
        let context = ToolContext::new(cwd, Arc::clone(&self.settings), cancel)
            .map_err(|error| HarnessError::ToolSetup(error.to_string()))?;
        let output = match tool.execute(&context, arguments).await {
            Ok(output) => output,
            Err(ToolError::Cancelled) => return Err(HarnessError::Cancelled),
            Err(error) => ToolOutput {
                content: format!("{TOOL_FAILED_PREFIX}{error}"),
                is_error: true,
            },
        };
        let status = if output.is_error {
            STATUS_ERROR
        } else {
            STATUS_OK
        };
        self.record_tool_event(
            session_id,
            EventKind::ToolCallCompleted,
            run_id,
            turn_id,
            &call.id,
            &call.name,
            status,
        )
        .await?;
        Ok(output)
    }

    #[allow(clippy::too_many_arguments)]
    async fn record_tool_event(
        &self,
        session_id: &str,
        kind: EventKind,
        run_id: &str,
        turn_id: &str,
        tool_call_id: &str,
        tool_name: &str,
        status: &str,
    ) -> Result<(), HarnessError> {
        self.append_event(
            session_id,
            kind,
            payload(&[
                (event_payload::RUN_ID, Value::String(run_id.to_owned())),
                (event_payload::TURN_ID, Value::String(turn_id.to_owned())),
                (
                    event_payload::TOOL_CALL_ID,
                    Value::String(tool_call_id.to_owned()),
                ),
                (
                    event_payload::TOOL_NAME,
                    Value::String(tool_name.to_owned()),
                ),
                (event_payload::STATUS, Value::String(status.to_owned())),
            ]),
        )
        .await
    }

    async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<(), HarnessError> {
        self.store.append_event(session_id, kind, payload).await?;
        Ok(())
    }
}

fn payload(pairs: &[(&str, Value)]) -> Value {
    let mut object = serde_json::Map::new();
    for (key, value) in pairs {
        object.insert((*key).to_owned(), value.clone());
    }
    Value::Object(object)
}

fn arguments_digest(raw: &str) -> String {
    let digest = digest(&SHA256, raw.as_bytes());
    let mut encoded = String::with_capacity(digest.as_ref().len() * 2);
    for byte in digest.as_ref() {
        encoded.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
        encoded.push(HEX_DIGITS[usize::from(byte & 0x0f)] as char);
    }
    encoded
}

fn truncate_chars(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut truncated: String = value.chars().take(limit).collect();
    truncated.push_str("...");
    truncated
}

fn risk_label(risk: ApprovalRisk) -> &'static str {
    match risk {
        ApprovalRisk::Low => RISK_LOW,
        ApprovalRisk::Medium => RISK_MEDIUM,
        ApprovalRisk::High => RISK_HIGH,
    }
}

fn decision_label(decision: ApprovalDecision) -> &'static str {
    match decision {
        ApprovalDecision::Allow => APPROVAL_DECISION_ALLOW,
        ApprovalDecision::Deny => APPROVAL_DECISION_DENY,
    }
}
