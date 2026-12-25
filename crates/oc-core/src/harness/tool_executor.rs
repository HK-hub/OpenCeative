//! 工具执行管线：Schema 校验 → 策略/护栏 → 审批 → 执行环境 → 结果治理。
//!
//! 内置工具、插件工具与未来 MCP 工具都必须经过 [`DefaultToolExecutor`]，
//! 由它统一发出事件、记录遥测、绑定审批并落实执行环境 fail-closed。

use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Instant;

use oc_protocol::{ApprovalDecision, EventKind};
use ring::digest::{SHA256, digest};
use serde_json::{Value, json};

use crate::config_system::EffectiveScope;
use crate::constants::event_payload;
use crate::domain::models::ApprovalRecord;
use crate::domain::repositories::{ApprovalRepository, EventRepository, SpillRepository};
use crate::harness::approval::{
    ApprovalError, ApprovalGateway, ApprovalPrompt, DEFAULT_APPROVAL_TTL_MS,
};
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::error::HarnessError;
use crate::harness::execution::{CancelToken, ExecutionEnvironmentResolver};
use crate::harness::policy::{
    PolicyAction, PolicyDecision, PolicyEvaluator, PolicyInput, PolicyScope, risk_label,
};
use crate::harness::provider::ProviderToolCall;
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{SpanSpec, SpanStatus, TelemetrySink};
use crate::harness::tool_schema::ToolSchemaValidator;
use crate::harness::tools::{ToolContext, ToolError, ToolOutput, ToolRegistry};

const STATUS_OK: &str = "ok";
const STATUS_ERROR: &str = "error";
const STATUS_DENIED: &str = "denied";
const STATUS_REJECTED: &str = "rejected";
const STATUS_UNKNOWN_TOOL: &str = "unknown_tool";
const STATUS_INVALID_ARGUMENTS: &str = "invalid_arguments";
const STATUS_EXECUTION_ENVIRONMENT_ERROR: &str = "execution_environment_error";
const APPROVAL_DECISION_ALLOW: &str = "allow";
const APPROVAL_DECISION_DENY: &str = "deny";
const APPROVAL_DECISION_EXPIRED: &str = "expired";
const APPROVAL_SUMMARY_LIMIT: usize = 300;
const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";
const REJECTED_BY_USER: &str = "用户拒绝了该工具调用。";
const APPROVAL_EXPIRED_MESSAGE: &str = "审批请求已过期，工具调用已拒绝。";
const DENIED_BY_POLICY: &str = "策略禁止该工具调用。";
const UNKNOWN_TOOL_PREFIX: &str = "未知工具：";
const INVALID_ARGUMENTS_PREFIX: &str = "工具参数不是合法 JSON：";
const SCHEMA_INVALID_PREFIX: &str = "工具参数不符合 schema：";
const TOOL_FAILED_PREFIX: &str = "工具执行失败：";
const EXECUTION_ENVIRONMENT_PREFIX: &str = "执行环境不可用：";
const OBLIGATION_ENVIRONMENT_PREFIX: &str = "策略要求的最小执行环境不满足：";
const TRUNCATED_SUFFIX: &str = "\n...[输出已截断]";
const SPILL_REFERENCE_PREFIX: &str = "\n...[输出已截断，完整内容引用：";
const SPILL_REFERENCE_SUFFIX: &str = "]";
const TELEMETRY_TOOL_ATTR: &str = "tool";

/// 工具执行管线异步结果类型。
pub type ToolExecutionFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// 一次工具执行请求。
#[derive(Debug, Clone)]
pub struct ToolExecutionRequest {
    /// 所属会话。
    pub session_id: String,
    /// 会话工作目录。
    pub cwd: PathBuf,
    /// 所属 run。
    pub run_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 工具调用序号。
    pub call_index: u32,
    /// 模型发起的工具调用。
    pub call: ProviderToolCall,
    /// 策略作用域上下文。
    pub policy_scope: PolicyScope,
    /// 配置中心作用域上下文。
    pub effective_scope: EffectiveScope,
    /// 审批绑定的 controller 租约 epoch。
    pub controller_epoch: Option<u64>,
}

/// 一次工具执行的完整记录。
#[derive(Debug, Clone, PartialEq)]
pub struct ToolExecutionRecord {
    /// 返回给模型/会话的输出。
    pub output: ToolOutput,
    /// 命中的策略决策。
    pub policy: PolicyDecision,
    /// 关联审批请求标识。
    pub approval_id: Option<String>,
    /// 稳定状态文本。
    pub status: String,
}

/// 工具执行器端口。
pub trait ToolExecutor: Send + Sync {
    /// 执行单个工具调用并完成事件/遥测记录。
    fn execute(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<ToolExecutionRecord, HarnessError>>;
}

/// 工具结果治理端口（截断与溢出存储）。
pub trait ToolResultPolicy: Send + Sync {
    /// 应用输出上限与溢出策略。
    fn apply(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>>;
}

/// 默认结果治理：超限时写入 SpillStore 并返回摘要与引用。
pub struct DefaultToolResultPolicy {
    max_chars: usize,
    spill: Option<Arc<dyn SpillRepository>>,
}

impl DefaultToolResultPolicy {
    /// 创建结果治理策略。
    pub fn new(max_chars: usize, spill: Option<Arc<dyn SpillRepository>>) -> Self {
        Self { max_chars, spill }
    }
}

impl ToolResultPolicy for DefaultToolResultPolicy {
    fn apply(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>> {
        Box::pin(async move {
            if output.content.chars().count() <= self.max_chars {
                return Ok(output);
            }
            let mut truncated: String = output.content.chars().take(self.max_chars).collect();
            if let Some(spill_store) = &self.spill {
                let spill = spill_store
                    .save(Some(&session_id), &tool_name, output.content)
                    .await?;
                truncated.push_str(SPILL_REFERENCE_PREFIX);
                truncated.push_str("spill:");
                truncated.push_str(&spill.id);
                truncated.push_str(SPILL_REFERENCE_SUFFIX);
            } else {
                truncated.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncated,
                is_error: output.is_error,
            })
        })
    }
}

/// 默认工具执行器依赖集合。
pub struct ToolExecutorDeps {
    /// 工具注册表。
    pub tools: Arc<dyn ToolRegistry>,
    /// 策略评估器（通常为 Pipeline）。
    pub policy: Arc<dyn PolicyEvaluator>,
    /// 审批网关。
    pub approvals: Arc<dyn ApprovalGateway>,
    /// 执行环境解析器。
    pub executions: Arc<ExecutionEnvironmentResolver>,
    /// Schema 校验器。
    pub validator: Arc<dyn ToolSchemaValidator>,
    /// 结果治理策略。
    pub result_policy: Arc<dyn ToolResultPolicy>,
    /// 事件仓储。
    pub events: Arc<dyn EventRepository>,
    /// 审批记录仓储（可选）。
    pub approval_store: Option<Arc<dyn ApprovalRepository>>,
    /// Harness 设置。
    pub settings: Arc<HarnessSettings>,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// 标识生成器。
    pub ids: Arc<dyn IdGenerator>,
    /// 遥测接收器。
    pub telemetry: Arc<dyn TelemetrySink>,
}

/// 默认工具执行器。
pub struct DefaultToolExecutor {
    deps: ToolExecutorDeps,
}

impl DefaultToolExecutor {
    /// 使用完整依赖集合创建执行器。
    pub fn new(deps: ToolExecutorDeps) -> Self {
        Self { deps }
    }
}

impl ToolExecutor for DefaultToolExecutor {
    fn execute(
        &self,
        request: ToolExecutionRequest,
        cancel: CancelToken,
    ) -> ToolExecutionFuture<'_, Result<ToolExecutionRecord, HarnessError>> {
        Box::pin(async move {
            let span = self.deps.telemetry.span(
                SpanSpec::new("tool.execute")
                    .with_attribute(TELEMETRY_TOOL_ATTR, request.call.name.clone()),
            );
            let started = Instant::now();
            let result = self.execute_inner(&request, cancel).await;
            let latency_ms = started.elapsed().as_secs_f64() * 1_000.0;
            self.deps.telemetry.histogram_ms(
                "tool.latency_ms",
                latency_ms,
                &[(TELEMETRY_TOOL_ATTR, request.call.name.as_str())],
            );
            self.deps.telemetry.counter(
                "tool.calls",
                1,
                &[(TELEMETRY_TOOL_ATTR, request.call.name.as_str())],
            );
            match &result {
                Ok(record) => span.finish(if record.output.is_error {
                    SpanStatus::Error("tool_error".to_owned())
                } else {
                    SpanStatus::Ok
                }),
                Err(error) => span.finish(SpanStatus::Error(error.failure_code().to_owned())),
            }
            result
        })
    }
}

impl DefaultToolExecutor {
    async fn execute_inner(
        &self,
        request: &ToolExecutionRequest,
        cancel: CancelToken,
    ) -> Result<ToolExecutionRecord, HarnessError> {
        let Some(tool) = self.deps.tools.get(&request.call.name) else {
            let output = ToolOutput {
                content: format!("{UNKNOWN_TOOL_PREFIX}{}", request.call.name),
                is_error: true,
            };
            self.record_completed(request, STATUS_UNKNOWN_TOOL).await?;
            return Ok(ToolExecutionRecord {
                output,
                policy: PolicyDecision::deny("工具未注册"),
                approval_id: None,
                status: STATUS_UNKNOWN_TOOL.to_owned(),
            });
        };

        let arguments: Value = match serde_json::from_str(&request.call.arguments) {
            Ok(arguments) => arguments,
            Err(error) => {
                let output = ToolOutput {
                    content: format!("{INVALID_ARGUMENTS_PREFIX}{error}"),
                    is_error: true,
                };
                self.record_completed(request, STATUS_INVALID_ARGUMENTS)
                    .await?;
                return Ok(ToolExecutionRecord {
                    output,
                    policy: PolicyDecision::deny("工具参数不是合法 JSON"),
                    approval_id: None,
                    status: STATUS_INVALID_ARGUMENTS.to_owned(),
                });
            }
        };

        if let Err(reason) = self
            .deps
            .validator
            .validate(&tool.parameters_schema(), &arguments)
        {
            let output = ToolOutput {
                content: format!("{SCHEMA_INVALID_PREFIX}{reason}"),
                is_error: true,
            };
            self.record_completed(request, STATUS_INVALID_ARGUMENTS)
                .await?;
            return Ok(ToolExecutionRecord {
                output,
                policy: PolicyDecision::deny(format!("schema 校验失败：{reason}")),
                approval_id: None,
                status: STATUS_INVALID_ARGUMENTS.to_owned(),
            });
        }

        let policy_input = PolicyInput::new(
            tool.name(),
            tool.risk(),
            arguments.clone(),
            request.cwd.clone(),
            request.policy_scope.clone(),
        );
        let decision = self.deps.policy.evaluate(&policy_input);
        let mut approval_id = None;

        if decision.action == PolicyAction::Deny {
            self.record_completed(request, STATUS_DENIED).await?;
            return Ok(ToolExecutionRecord {
                output: ToolOutput {
                    content: if decision.reason.trim().is_empty() {
                        DENIED_BY_POLICY.to_owned()
                    } else {
                        format!("{DENIED_BY_POLICY}（{}）", decision.reason)
                    },
                    is_error: true,
                },
                policy: decision,
                approval_id: None,
                status: STATUS_DENIED.to_owned(),
            });
        }

        if decision.action == PolicyAction::Ask {
            let id = self.deps.ids.new_id();
            let digest = arguments_digest(&request.call.arguments);
            let ttl_ms = decision
                .obligations
                .approval_ttl_ms
                .unwrap_or(DEFAULT_APPROVAL_TTL_MS);
            let now_ms = self.deps.clock.now_ms();
            let expires_at_ms = Some(now_ms.saturating_add(ttl_ms));
            let risk = tool.risk();
            let summary = format!(
                "工具 {} 请求执行（风险 {}），参数：{}",
                tool.name(),
                risk_label(risk),
                truncate_chars(&request.call.arguments, APPROVAL_SUMMARY_LIMIT)
            );
            if let Some(store) = &self.deps.approval_store {
                store
                    .create_pending(ApprovalRecord {
                        id: id.clone(),
                        session_id: request.session_id.clone(),
                        run_id: Some(request.run_id.clone()),
                        turn_id: Some(request.turn_id.clone()),
                        tool_call_id: request.call.id.clone(),
                        tool_name: Some(tool.name().to_owned()),
                        call_index: Some(request.call_index),
                        arguments_digest: Some(digest.clone()),
                        risk: risk_label(risk).to_owned(),
                        summary: summary.clone(),
                        expires_at_ms,
                        decision: None,
                        created_at_ms: now_ms,
                    })
                    .await?;
            }
            self.append_event(
                &request.session_id,
                EventKind::ApprovalRequested,
                json!({
                    event_payload::RUN_ID: request.run_id,
                    event_payload::TURN_ID: request.turn_id,
                    event_payload::APPROVAL_ID: id,
                    event_payload::TOOL_CALL_ID: request.call.id,
                    event_payload::TOOL_NAME: request.call.name,
                    event_payload::RISK: risk_label(risk),
                    event_payload::SUMMARY: summary,
                    event_payload::CALL_INDEX: request.call_index,
                    event_payload::ARGUMENTS_DIGEST: digest,
                }),
            )
            .await?;
            let prompt = ApprovalPrompt {
                id: id.clone(),
                session_id: request.session_id.clone(),
                run_id: request.run_id.clone(),
                tool_call_id: request.call.id.clone(),
                tool_name: request.call.name.clone(),
                risk,
                summary,
                call_index: request.call_index,
                arguments_digest: digest,
                controller_epoch: request.controller_epoch,
                expires_at_ms,
            };
            match self
                .deps
                .approvals
                .request_approval(prompt, cancel.clone())
                .await
            {
                Ok(approval_decision) => {
                    let decision_label = match approval_decision {
                        ApprovalDecision::Allow => APPROVAL_DECISION_ALLOW,
                        ApprovalDecision::Deny => APPROVAL_DECISION_DENY,
                    };
                    self.append_event(
                        &request.session_id,
                        EventKind::ApprovalResolved,
                        json!({
                            event_payload::RUN_ID: request.run_id,
                            event_payload::TURN_ID: request.turn_id,
                            event_payload::APPROVAL_ID: id,
                            event_payload::TOOL_CALL_ID: request.call.id,
                            event_payload::DECISION: decision_label,
                        }),
                    )
                    .await?;
                    if approval_decision == ApprovalDecision::Deny {
                        self.record_completed(request, STATUS_REJECTED).await?;
                        return Ok(ToolExecutionRecord {
                            output: ToolOutput {
                                content: REJECTED_BY_USER.to_owned(),
                                is_error: true,
                            },
                            policy: decision,
                            approval_id: Some(id),
                            status: STATUS_REJECTED.to_owned(),
                        });
                    }
                    approval_id = Some(id);
                }
                Err(ApprovalError::Cancelled) => return Err(HarnessError::Cancelled),
                Err(ApprovalError::Expired) => {
                    self.append_event(
                        &request.session_id,
                        EventKind::ApprovalResolved,
                        json!({
                            event_payload::RUN_ID: request.run_id,
                            event_payload::TURN_ID: request.turn_id,
                            event_payload::APPROVAL_ID: id,
                            event_payload::TOOL_CALL_ID: request.call.id,
                            event_payload::DECISION: APPROVAL_DECISION_EXPIRED,
                        }),
                    )
                    .await?;
                    self.record_completed(request, STATUS_REJECTED).await?;
                    return Ok(ToolExecutionRecord {
                        output: ToolOutput {
                            content: APPROVAL_EXPIRED_MESSAGE.to_owned(),
                            is_error: true,
                        },
                        policy: decision,
                        approval_id: Some(id),
                        status: STATUS_REJECTED.to_owned(),
                    });
                }
                Err(error) => return Err(HarnessError::Approval(error)),
            }
        }

        if *cancel.borrow() {
            return Err(HarnessError::Cancelled);
        }

        let environment = match self.deps.executions.resolve(&request.effective_scope).await {
            Ok(environment) => environment,
            Err(error) => {
                self.record_completed(request, STATUS_EXECUTION_ENVIRONMENT_ERROR)
                    .await?;
                return Ok(ToolExecutionRecord {
                    output: ToolOutput {
                        content: format!("{EXECUTION_ENVIRONMENT_PREFIX}{error}"),
                        is_error: true,
                    },
                    policy: decision,
                    approval_id,
                    status: STATUS_EXECUTION_ENVIRONMENT_ERROR.to_owned(),
                });
            }
        };
        if let Some(required) = decision.obligations.minimum_environment
            && environment.kind() != required
        {
            self.record_completed(request, STATUS_EXECUTION_ENVIRONMENT_ERROR)
                .await?;
            return Ok(ToolExecutionRecord {
                output: ToolOutput {
                    content: format!(
                        "{OBLIGATION_ENVIRONMENT_PREFIX}需要 {}，当前 {}",
                        required.as_str(),
                        environment.kind().as_str()
                    ),
                    is_error: true,
                },
                policy: decision,
                approval_id,
                status: STATUS_EXECUTION_ENVIRONMENT_ERROR.to_owned(),
            });
        }

        self.record_event_with_status(request, EventKind::ToolCallStarted, STATUS_OK)
            .await?;
        let context = ToolContext::new(
            &request.cwd,
            Arc::clone(&self.deps.settings),
            cancel.clone(),
            environment,
        )
        .map_err(|error| HarnessError::ToolSetup(error.to_string()))?;
        let raw_output = match tool.execute(&context, arguments).await {
            Ok(output) => output,
            Err(ToolError::Cancelled) => return Err(HarnessError::Cancelled),
            Err(error) => ToolOutput {
                content: format!("{TOOL_FAILED_PREFIX}{error}"),
                is_error: true,
            },
        };
        let output = self
            .deps
            .result_policy
            .apply(
                request.session_id.clone(),
                tool.name().to_owned(),
                raw_output,
            )
            .await?;
        let status = if output.is_error {
            STATUS_ERROR
        } else {
            STATUS_OK
        };
        self.record_completed(request, status).await?;
        Ok(ToolExecutionRecord {
            output,
            policy: decision,
            approval_id,
            status: status.to_owned(),
        })
    }

    async fn record_completed(
        &self,
        request: &ToolExecutionRequest,
        status: &str,
    ) -> Result<(), HarnessError> {
        self.record_event_with_status(request, EventKind::ToolCallCompleted, status)
            .await
    }

    async fn record_event_with_status(
        &self,
        request: &ToolExecutionRequest,
        kind: EventKind,
        status: &str,
    ) -> Result<(), HarnessError> {
        self.append_event(
            &request.session_id,
            kind,
            json!({
                event_payload::RUN_ID: request.run_id,
                event_payload::TURN_ID: request.turn_id,
                event_payload::TOOL_CALL_ID: request.call.id,
                event_payload::TOOL_NAME: request.call.name,
                event_payload::STATUS: status,
            }),
        )
        .await
    }

    async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<(), HarnessError> {
        self.deps
            .events
            .append_event(session_id, kind, payload)
            .await?;
        Ok(())
    }
}

pub(crate) fn arguments_digest(raw: &str) -> String {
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
