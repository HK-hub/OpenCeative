//! Agent Loop 状态机驱动：`StateMachineAgentLoop` 与 Turn 协调。
//!
//! 所有依赖均通过端口注入：会话/消息/事件/快照仓储、Provider、
//! ContextAssembler、CompactionEngine、ToolExecutor、时钟、ID 与遥测。
//! 本模块只编排 `AgentRun` 状态机、持久化快照与事件，不直接访问 SQL、
//! HTTP 或文件系统。

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use oc_agent::{AgentRun, AgentRunConfig, RunPhase, ToolResult};
use oc_protocol::{
    AgentRunStep, EventKind, MessageRole, Session, ToolCallSpec, ToolTicket, TurnResultStatus,
    TurnStartResult,
};
use serde_json::{Value, json};
use tokio::sync::watch;

use crate::Store;
use crate::config_system::{ConfigService, DefaultConfigValidator, EffectiveScope};
use crate::constants::event_payload;
use crate::domain::error::StoreError;
use crate::domain::models::RunSnapshot;
use crate::domain::repositories::{
    CompactionRepository, EventRepository, MessageRepository, RunSnapshotRepository,
    SessionRepository,
};
use crate::harness::Harness;
use crate::harness::clock::{Clock, IdGenerator, SystemClock, UuidIdGenerator};
use crate::harness::compaction::{
    CompactionEngine, CompactionError, CompactionPolicy, CompactionRequest,
    DefaultCompactionEngine, ProviderSummaryGenerator, RecentTokenCutPointSelector,
};
use crate::harness::context::{
    ApproxTokenEstimator, ContextAssembler, ContextRequest, DefaultContextAssembler, TokenEstimator,
};
use crate::harness::error::HarnessError;
use crate::harness::execution::{ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver};
use crate::harness::policy::{PolicyEvaluator, PolicyPipeline, PolicyScope};
use crate::harness::provider::{
    ChatProvider, ChatRequest, ProviderError, ProviderToolCall, ToolDefinition,
};
use crate::harness::settings::HarnessSettings;
use crate::harness::telemetry::{InMemoryTelemetry, SpanSpec, SpanStatus, TelemetrySink};
use crate::harness::tool_executor::{
    DefaultToolExecutor, DefaultToolResultPolicy, ToolExecutionRequest, ToolExecutor,
    ToolExecutorDeps, arguments_digest,
};
use crate::harness::tool_schema::JsonSchemaValidator;
use crate::harness::tools::ToolRegistry;

const MISSING_PROVIDER_CALL: &str = "工具 ticket 缺少对应的 Provider 调用";
const RECOVERY_FAILURE_REASON: &str = "recovered_after_crash";
const CANCELLED_REASON: &str = "cancelled";
const TELEMETRY_MODEL_ATTR: &str = "model";

/// Agent Loop 异步调用返回类型。
pub type AgentLoopFuture<'a, T> =
    std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'a>>;

/// 一次 Agent Loop 请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoopRequest {
    /// 目标会话。
    pub session_id: String,
    /// 用户输入。
    pub prompt: String,
}

/// 可替换的 Agent Loop 端口。
pub trait AgentLoop: Send + Sync {
    /// 执行一轮完整 turn。
    fn run(
        &self,
        request: LoopRequest,
        cancel: watch::Receiver<bool>,
    ) -> AgentLoopFuture<'_, Result<TurnStartResult, HarnessError>>;
}

/// Turn 协调错误。
#[derive(Debug, thiserror::Error)]
pub enum TurnError {
    /// 存储访问失败。
    #[error("存储错误：{0}")]
    Store(#[from] StoreError),
}

/// 崩溃恢复动作。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryAction {
    /// 将未完成 run 标记为终止，避免自动重放非幂等工具。
    MarkedTerminated,
}

/// 单个被恢复的 run。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveredRun {
    /// 被恢复的 run。
    pub run_id: String,
    /// 所属会话。
    pub session_id: String,
    /// 所属 turn。
    pub turn_id: String,
    /// 执行的恢复动作。
    pub action: RecoveryAction,
}

/// 恢复报告。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryReport {
    /// 本次启动恢复处理的 run 列表。
    pub recovered: Vec<RecoveredRun>,
}

/// Turn 协调器端口：并发登记、取消与崩溃恢复。
pub trait TurnCoordinator: Send + Sync {
    /// 取消会话中运行中的 turn。
    fn cancel_turn(&self, session_id: &str) -> bool;
    /// 扫描未完成快照并安全终止。
    fn recover_turns(&self) -> AgentLoopFuture<'_, Result<RecoveryReport, TurnError>>;
}

/// 管理每个会话至多一个运行中 turn 的注册表，并负责快照恢复。
pub struct TurnRegistry {
    active: Mutex<HashMap<String, watch::Sender<bool>>>,
    snapshots: Option<Arc<dyn RunSnapshotRepository>>,
    events: Option<Arc<dyn EventRepository>>,
    clock: Arc<dyn Clock>,
}

impl Default for TurnRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl TurnRegistry {
    /// 创建仅内存登记的 turn 注册表。
    pub fn new() -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            snapshots: None,
            events: None,
            clock: Arc::new(SystemClock),
        }
    }

    /// 创建支持崩溃恢复的 turn 注册表。
    pub fn with_recovery(
        snapshots: Arc<dyn RunSnapshotRepository>,
        events: Arc<dyn EventRepository>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self {
            active: Mutex::new(HashMap::new()),
            snapshots: Some(snapshots),
            events: Some(events),
            clock,
        }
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

impl TurnCoordinator for TurnRegistry {
    fn cancel_turn(&self, session_id: &str) -> bool {
        self.cancel(session_id)
    }

    fn recover_turns(&self) -> AgentLoopFuture<'_, Result<RecoveryReport, TurnError>> {
        Box::pin(async move {
            let (Some(snapshots), Some(events)) = (&self.snapshots, &self.events) else {
                return Ok(RecoveryReport::default());
            };
            let incomplete = snapshots.list_incomplete().await?;
            let mut recovered = Vec::with_capacity(incomplete.len());
            let now = self.clock.now_ms();
            for snapshot in incomplete {
                let payload = json!({
                    event_payload::RUN_ID: snapshot.run_id,
                    event_payload::TURN_ID: snapshot.turn_id,
                    event_payload::REASON: RECOVERY_FAILURE_REASON,
                    event_payload::MODEL_CALLS: snapshot.model_calls,
                });
                if let Err(error) = events
                    .append_event(&snapshot.session_id, EventKind::TurnFailed, payload)
                    .await
                {
                    tracing::warn!(
                        run_id = %snapshot.run_id,
                        error = %error,
                        "恢复未完成 run 时记录 TurnFailed 事件失败"
                    );
                }
                snapshots
                    .save(
                        snapshot
                            .clone()
                            .finish(Some(RECOVERY_FAILURE_REASON.to_owned()), now),
                    )
                    .await?;
                recovered.push(RecoveredRun {
                    run_id: snapshot.run_id,
                    session_id: snapshot.session_id,
                    turn_id: snapshot.turn_id,
                    action: RecoveryAction::MarkedTerminated,
                });
            }
            Ok(RecoveryReport { recovered })
        })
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

/// 基于 `AgentRun` 状态机的 Agent Loop 实现。
#[derive(Clone)]
pub struct StateMachineAgentLoop {
    sessions: Arc<dyn SessionRepository>,
    messages: Arc<dyn MessageRepository>,
    events: Arc<dyn EventRepository>,
    compactions: Arc<dyn CompactionRepository>,
    run_snapshots: Arc<dyn RunSnapshotRepository>,
    provider: Arc<dyn ChatProvider>,
    context: Arc<dyn ContextAssembler>,
    compaction: Arc<dyn CompactionEngine>,
    tools: Arc<dyn ToolRegistry>,
    executor: Arc<dyn ToolExecutor>,
    settings: Arc<HarnessSettings>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
    telemetry: Arc<dyn TelemetrySink>,
}

/// 兼容旧类型的别名。
pub type AgentDriver = StateMachineAgentLoop;

impl StateMachineAgentLoop {
    /// 使用 Store 与显式端口兼容构造 Driver（测试与旧调用路径）。
    pub fn new(
        store: Store,
        provider: Arc<dyn ChatProvider>,
        tools: Arc<dyn ToolRegistry>,
        policy: Arc<dyn PolicyEvaluator>,
        approvals: Arc<dyn crate::harness::approval::ApprovalGateway>,
        settings: Arc<HarnessSettings>,
    ) -> Self {
        let repositories = store.repositories().clone();
        let clock: Arc<dyn Clock> = Arc::new(SystemClock);
        let ids: Arc<dyn IdGenerator> = Arc::new(UuidIdGenerator);
        let telemetry: Arc<dyn TelemetrySink> = Arc::new(InMemoryTelemetry::new());
        let estimator: Arc<dyn TokenEstimator> = Arc::new(ApproxTokenEstimator::default());
        let context: Arc<dyn ContextAssembler> =
            Arc::new(DefaultContextAssembler::builtin(Arc::clone(&estimator)));
        let compaction: Arc<dyn CompactionEngine> = Arc::new(DefaultCompactionEngine::new(
            repositories.messages.clone(),
            repositories.compactions.clone(),
            Arc::clone(&estimator),
            Arc::new(RecentTokenCutPointSelector),
            Arc::new(ProviderSummaryGenerator::new(Arc::clone(&provider))),
            Arc::clone(&clock),
        ));
        let config_service: Arc<dyn crate::config_system::ConfigResolver> = Arc::new(
            ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator)),
        );
        let executions = Arc::new(ExecutionEnvironmentResolver::new(
            Arc::new(ExecutionEnvironmentRegistry::builtin()),
            config_service,
        ));
        let policy: Arc<dyn PolicyEvaluator> = Arc::new(PolicyPipeline::builtin(policy));
        let result_policy = Arc::new(DefaultToolResultPolicy::new(
            settings.max_tool_output_chars,
            Some(repositories.spills.clone()),
        ));
        let executor: Arc<dyn ToolExecutor> =
            Arc::new(DefaultToolExecutor::new(ToolExecutorDeps {
                tools: Arc::clone(&tools),
                policy,
                approvals,
                executions,
                validator: Arc::new(JsonSchemaValidator),
                result_policy,
                events: repositories.events.clone(),
                approval_store: Some(repositories.approvals.clone()),
                settings: Arc::clone(&settings),
                clock: Arc::clone(&clock),
                ids: Arc::clone(&ids),
                telemetry: Arc::clone(&telemetry),
            }));
        Self {
            sessions: repositories.sessions.clone(),
            messages: repositories.messages.clone(),
            events: repositories.events.clone(),
            compactions: repositories.compactions.clone(),
            run_snapshots: repositories.run_snapshots.clone(),
            provider,
            context,
            compaction,
            tools,
            executor,
            settings,
            clock,
            ids,
            telemetry,
        }
    }

    /// 从已装配的 [`Harness`] 克隆全部端口构造 Loop。
    pub fn from_harness(harness: &Harness) -> Self {
        Self {
            sessions: harness.repositories.sessions.clone(),
            messages: harness.repositories.messages.clone(),
            events: harness.repositories.events.clone(),
            compactions: harness.repositories.compactions.clone(),
            run_snapshots: harness.repositories.run_snapshots.clone(),
            provider: Arc::clone(&harness.provider),
            context: Arc::clone(&harness.context),
            compaction: Arc::clone(&harness.compaction),
            tools: Arc::clone(&harness.tools),
            executor: Arc::clone(&harness.executor),
            settings: Arc::clone(&harness.settings),
            clock: Arc::clone(&harness.clock),
            ids: Arc::clone(&harness.ids),
            telemetry: Arc::clone(&harness.telemetry),
        }
    }

    /// 执行一轮对话：用户输入 → 模型 → 工具/审批 → 模型 → 最终答复。
    pub async fn run_turn(
        &self,
        session_id: &str,
        prompt: String,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        self.settings.validate()?;
        let session = self
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
        let run_id = self.ids.new_id();
        let turn_id = self.ids.new_id();
        let config =
            AgentRunConfig::from_settings(&run_id, session_id, &turn_id, &self.settings.agent)?;
        let mut run = AgentRun::new(config);
        let turn_span = self
            .telemetry
            .span(SpanSpec::new("turn").with_attribute("session_id", session_id));
        let turn_started = Instant::now();

        self.messages
            .append_message(session_id, MessageRole::User, prompt, Vec::new(), None)
            .await?;
        self.append_event(
            session_id,
            EventKind::TurnStarted,
            json!({
                event_payload::RUN_ID: run_id,
                event_payload::TURN_ID: turn_id,
            }),
        )
        .await?;
        self.save_snapshot(RunSnapshot::new(
            &run_id,
            session_id,
            &turn_id,
            phase_name(run.phase()),
            run.model_calls(),
            Vec::new(),
            self.clock.now_ms(),
        ))
        .await?;
        self.telemetry.counter("turn.started", 1, &[]);

        let result = self
            .run_loop(&session, &run_id, &turn_id, &mut run, cancel)
            .await;
        let duration_ms = turn_started.elapsed().as_secs_f64() * 1_000.0;
        self.telemetry
            .histogram_ms("turn.latency_ms", duration_ms, &[]);

        match result {
            Ok(outcome) => {
                turn_span.finish(SpanStatus::Ok);
                Ok(outcome)
            }
            Err(HarnessError::Cancelled) => {
                let _ = run.cancel();
                self.append_event(
                    session_id,
                    EventKind::TurnCancelled,
                    json!({
                        event_payload::RUN_ID: run_id,
                        event_payload::TURN_ID: turn_id,
                        event_payload::MODEL_CALLS: run.model_calls(),
                    }),
                )
                .await?;
                let snapshot = self.build_snapshot(&run_id, session_id, &turn_id, &run, Vec::new());
                let _ = self
                    .save_snapshot(
                        snapshot.finish(Some(CANCELLED_REASON.to_owned()), self.clock.now_ms()),
                    )
                    .await;
                self.telemetry.counter("turn.cancelled", 1, &[]);
                turn_span.finish(SpanStatus::Error(CANCELLED_REASON.to_owned()));
                Ok(TurnStartResult {
                    run_id,
                    turn_id,
                    status: TurnResultStatus::Cancelled,
                    final_response: String::new(),
                    model_calls: run.model_calls(),
                })
            }
            Err(error) => {
                let failure_code = error.failure_code();
                let _ = self
                    .append_event(
                        session_id,
                        EventKind::TurnFailed,
                        json!({
                            event_payload::RUN_ID: run_id,
                            event_payload::TURN_ID: turn_id,
                            event_payload::REASON: failure_code,
                            event_payload::MODEL_CALLS: run.model_calls(),
                        }),
                    )
                    .await;
                let snapshot = self.build_snapshot(&run_id, session_id, &turn_id, &run, Vec::new());
                let _ = self
                    .save_snapshot(
                        snapshot.finish(Some(failure_code.to_owned()), self.clock.now_ms()),
                    )
                    .await;
                self.telemetry
                    .counter("turn.failed", 1, &[("reason", failure_code)]);
                turn_span.finish(SpanStatus::Error(failure_code.to_owned()));
                Err(error)
            }
        }
    }

    async fn run_loop(
        &self,
        session: &Session,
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
                    let mut messages = self.messages.list_messages(&session.id).await?;
                    let mut compaction = self.compactions.latest_compaction(&session.id).await?;
                    let tools = self.tools.definitions();
                    let estimated = self.context.estimate(&ContextRequest {
                        system_prompt: &self.settings.system_prompt,
                        messages: &messages,
                        compaction: compaction.as_ref(),
                        tools: &tools,
                    });
                    if self.settings.auto_compact
                        && estimated >= self.settings.effective_context_limit()
                    {
                        let policy = self.compaction_policy(tools.clone());
                        match self
                            .compaction
                            .compact(
                                CompactionRequest {
                                    session_id: session.id.clone(),
                                    instructions: None,
                                    policy,
                                },
                                cancel.clone(),
                            )
                            .await
                        {
                            Ok(_) => {
                                compaction =
                                    self.compactions.latest_compaction(&session.id).await?;
                                messages = self.messages.list_messages(&session.id).await?;
                                self.telemetry.counter("compaction.auto", 1, &[]);
                            }
                            Err(CompactionError::Cancelled) => {
                                return Err(HarnessError::Cancelled);
                            }
                            Err(error) => return Err(HarnessError::Compaction(error)),
                        }
                    }
                    let projection = self.context.assemble(&ContextRequest {
                        system_prompt: &self.settings.system_prompt,
                        messages: &messages,
                        compaction: compaction.as_ref(),
                        tools: &tools,
                    });
                    let request = ChatRequest {
                        model: self.settings.default_model.clone(),
                        messages: projection.messages,
                        tools,
                    };
                    let model_span =
                        self.telemetry
                            .span(SpanSpec::new("model.call").with_attribute(
                                TELEMETRY_MODEL_ATTR,
                                self.settings.default_model.clone(),
                            ));
                    let model_started = Instant::now();
                    let response = match self.provider.complete(request, cancel.clone()).await {
                        Ok(response) => {
                            self.telemetry.histogram_ms(
                                "model.latency_ms",
                                model_started.elapsed().as_secs_f64() * 1_000.0,
                                &[(TELEMETRY_MODEL_ATTR, self.settings.default_model.as_str())],
                            );
                            self.telemetry.counter(
                                "tokens.input",
                                response.usage.input_tokens,
                                &[(TELEMETRY_MODEL_ATTR, self.settings.default_model.as_str())],
                            );
                            self.telemetry.counter(
                                "tokens.output",
                                response.usage.output_tokens,
                                &[(TELEMETRY_MODEL_ATTR, self.settings.default_model.as_str())],
                            );
                            model_span.finish(SpanStatus::Ok);
                            response
                        }
                        Err(ProviderError::Cancelled) => {
                            model_span.finish(SpanStatus::Error(CANCELLED_REASON.to_owned()));
                            return Err(HarnessError::Cancelled);
                        }
                        Err(error) => {
                            model_span
                                .finish(SpanStatus::Error(error.failure_kind_name().to_owned()));
                            return Err(HarnessError::Provider(error));
                        }
                    };

                    if response.tool_calls.is_empty() {
                        let content = response.content.unwrap_or_default();
                        if content.trim().is_empty() {
                            return Err(HarnessError::EmptyModelResponse);
                        }
                        self.messages
                            .append_message(
                                &session.id,
                                MessageRole::Assistant,
                                content.clone(),
                                Vec::new(),
                                None,
                            )
                            .await?;
                        self.append_event(
                            &session.id,
                            EventKind::AssistantMessage,
                            json!({
                                event_payload::RUN_ID: run_id,
                                event_payload::TURN_ID: turn_id,
                                event_payload::CONTENT: content,
                            }),
                        )
                        .await?;
                        run.record_model_response(Vec::new(), Some(content))?;
                        self.save_snapshot(self.build_snapshot(
                            run_id,
                            &session.id,
                            turn_id,
                            run,
                            Vec::new(),
                        ))
                        .await?;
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
                    self.messages
                        .append_message(
                            &session.id,
                            MessageRole::Assistant,
                            response.content.clone().unwrap_or_default(),
                            call_specs,
                            None,
                        )
                        .await?;

                    let mut tickets = Vec::with_capacity(response.tool_calls.len());
                    for (index, call) in response.tool_calls.iter().enumerate() {
                        let call_index = u32::try_from(index).map_err(|_| {
                            HarnessError::Internal("工具调用数量超过 u32 上限".to_owned())
                        })?;
                        tickets.push(ToolTicket {
                            id: self.ids.new_id(),
                            run_id: run_id.to_owned(),
                            call_index,
                            tool_name: call.name.clone(),
                            arguments_digest: arguments_digest(&call.arguments),
                            issued_at_ms: self.clock.now_ms(),
                        });
                    }
                    pending_tool_calls = response.tool_calls;
                    run.record_model_response(tickets, None)?;
                    self.save_snapshot(self.build_snapshot(
                        run_id,
                        &session.id,
                        turn_id,
                        run,
                        pending_tool_calls.clone(),
                    ))
                    .await?;
                }
                AgentRunStep::CallTools { tickets } => {
                    for ticket in tickets {
                        if *cancel.borrow() {
                            return Err(HarnessError::Cancelled);
                        }
                        let call = pending_tool_calls
                            .get(ticket.call_index as usize)
                            .cloned()
                            .ok_or_else(|| {
                                HarnessError::Internal(MISSING_PROVIDER_CALL.to_owned())
                            })?;
                        let effective_scope = EffectiveScope {
                            project_id: Some(session.project_id.clone()),
                            mode: None,
                            agent_profile: None,
                            session_id: Some(session.id.clone()),
                        };
                        let policy_scope = PolicyScope {
                            project_id: Some(session.project_id.clone()),
                            mode: None,
                            agent_profile: None,
                            session_id: Some(session.id.clone()),
                        };
                        let record = self
                            .executor
                            .execute(
                                ToolExecutionRequest {
                                    session_id: session.id.clone(),
                                    cwd: PathBuf::from(&session.cwd),
                                    run_id: run_id.to_owned(),
                                    turn_id: turn_id.to_owned(),
                                    call_index: ticket.call_index,
                                    call: call.clone(),
                                    policy_scope,
                                    effective_scope,
                                    controller_epoch: session
                                        .controller
                                        .as_ref()
                                        .map(|controller| controller.lease_epoch),
                                },
                                cancel.clone(),
                            )
                            .await?;
                        self.messages
                            .append_message(
                                &session.id,
                                MessageRole::Tool,
                                record.output.content.clone(),
                                Vec::new(),
                                Some(call.id.clone()),
                            )
                            .await?;
                        run.record_tool_result(ToolResult {
                            ticket_id: ticket.id,
                            output: record.output.content,
                            is_error: record.output.is_error,
                        })?;
                        pending_tool_calls.retain(|pending| pending.id != call.id);
                        self.save_snapshot(self.build_snapshot(
                            run_id,
                            &session.id,
                            turn_id,
                            run,
                            pending_tool_calls.clone(),
                        ))
                        .await?;
                    }
                    pending_tool_calls.clear();
                }
                AgentRunStep::Done { final_response } => {
                    self.append_event(
                        &session.id,
                        EventKind::TurnCompleted,
                        json!({
                            event_payload::RUN_ID: run_id,
                            event_payload::TURN_ID: turn_id,
                            event_payload::CONTENT: final_response,
                            event_payload::MODEL_CALLS: run.model_calls(),
                        }),
                    )
                    .await?;
                    self.save_snapshot(
                        self.build_snapshot(run_id, &session.id, turn_id, run, Vec::new())
                            .finish(None, self.clock.now_ms()),
                    )
                    .await?;
                    self.telemetry.counter("turn.completed", 1, &[]);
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

    fn compaction_policy(&self, tools: Vec<ToolDefinition>) -> CompactionPolicy {
        CompactionPolicy {
            system_prompt: self.settings.system_prompt.clone(),
            model: self.settings.default_model.clone(),
            keep_recent_tokens: self.settings.keep_recent_tokens,
            max_input_chars: self.settings.max_compaction_input_chars,
            tools,
        }
    }

    fn build_snapshot(
        &self,
        run_id: &str,
        session_id: &str,
        turn_id: &str,
        run: &AgentRun,
        pending_tool_calls: Vec<ProviderToolCall>,
    ) -> RunSnapshot {
        RunSnapshot::new(
            run_id,
            session_id,
            turn_id,
            phase_name(run.phase()),
            run.model_calls(),
            pending_tool_calls,
            self.clock.now_ms(),
        )
    }

    async fn save_snapshot(&self, snapshot: RunSnapshot) -> Result<(), HarnessError> {
        self.run_snapshots.save(snapshot).await?;
        Ok(())
    }

    async fn append_event(
        &self,
        session_id: &str,
        kind: EventKind,
        payload: Value,
    ) -> Result<(), HarnessError> {
        self.events.append_event(session_id, kind, payload).await?;
        Ok(())
    }
}

impl AgentLoop for StateMachineAgentLoop {
    fn run(
        &self,
        request: LoopRequest,
        cancel: watch::Receiver<bool>,
    ) -> AgentLoopFuture<'_, Result<TurnStartResult, HarnessError>> {
        Box::pin(async move {
            self.run_turn(&request.session_id, request.prompt, cancel)
                .await
        })
    }
}

fn phase_name(phase: &RunPhase) -> &'static str {
    match phase {
        RunPhase::Ready => "ready",
        RunPhase::AwaitingModel { .. } => "awaiting_model",
        RunPhase::ToolsReady { .. } => "tools_ready",
        RunPhase::AwaitingToolResults { .. } => "awaiting_tool_results",
        RunPhase::Completed => "completed",
        RunPhase::Cancelled => "cancelled",
        RunPhase::Failed { .. } => "failed",
    }
}
