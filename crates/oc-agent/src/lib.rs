//! 无 IO、可序列化、可恢复的 `AgentRun` 纯状态机。
//!
//! 本 crate 只负责 Agent 的决策：模型步数预算、模型响应与工具 ticket 校验、
//! 工具结果收敛和终止状态。所有网络、文件、数据库与进程调用都必须由
//! `oc-core` 中的 driver 完成。

#![forbid(unsafe_code)]

use std::collections::BTreeSet;

use oc_protocol::{AgentRunStep, ToolTicket};
use serde::{Deserialize, Serialize};

/// 未显式配置时默认允许的最大模型调用次数。
pub const DEFAULT_MAX_MODEL_CALLS: u32 = 16;

/// 未来可由用户、项目或 Agent Profile 覆盖的 Agent 运行设置。
///
/// 当前先收敛模型步数预算；新增超时、重试或工具配额时应扩展本结构，
/// 而不是在状态机内部增加魔法数字。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSettings {
    /// 单次 AgentRun 允许的最大模型调用次数。
    pub max_model_calls: u32,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            max_model_calls: DEFAULT_MAX_MODEL_CALLS,
        }
    }
}

/// 单次 AgentRun 的不可变身份与预算配置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRunConfig {
    /// 当前 run 的稳定标识。
    pub run_id: String,
    /// 所属会话标识。
    pub session_id: String,
    /// 所属 turn 标识。
    pub turn_id: String,
    /// 允许的最大模型调用次数。
    pub max_model_calls: u32,
}

impl AgentRunConfig {
    /// 使用显式预算创建运行配置。
    pub fn new(
        run_id: impl Into<String>,
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        max_model_calls: u32,
    ) -> Self {
        Self {
            run_id: run_id.into(),
            session_id: session_id.into(),
            turn_id: turn_id.into(),
            max_model_calls,
        }
    }

    /// 从 AgentSettings 解析预算并创建运行配置。
    ///
    /// 当 `max_model_calls` 为 0 时返回错误，避免创建一个必然失败的运行。
    pub fn from_settings(
        run_id: impl Into<String>,
        session_id: impl Into<String>,
        turn_id: impl Into<String>,
        settings: &AgentSettings,
    ) -> Result<Self, AgentSettingsError> {
        if settings.max_model_calls == 0 {
            return Err(AgentSettingsError::ZeroMaxModelCalls);
        }
        Ok(Self::new(
            run_id,
            session_id,
            turn_id,
            settings.max_model_calls,
        ))
    }
}

/// AgentSettings 校验失败的原因。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentSettingsError {
    /// 模型步数预算不能为 0。
    #[error("max_model_calls 必须大于 0")]
    ZeroMaxModelCalls,
}

/// 工具执行完成后回传给状态机的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    /// 对应的单次工具 ticket 标识。
    pub ticket_id: String,
    /// 工具输出或错误文本。
    pub output: String,
    /// 工具是否以错误状态结束。
    pub is_error: bool,
}

/// `AgentRun` 的显式阶段；序列化后可用于跨进程恢复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunPhase {
    /// 已就绪，可发起下一次模型调用。
    Ready,
    /// 正在等待指定序号的模型响应。
    AwaitingModel {
        /// 从 1 开始的模型调用序号。
        step: u32,
    },
    /// 模型已返回 ticket，等待 driver 接管为工具执行步骤。
    ToolsReady {
        /// 待执行的工具 ticket 批次。
        tickets: Vec<ToolTicket>,
    },
    /// 工具正在执行，等待全部 ticket 返回结果。
    AwaitingToolResults {
        /// 尚未返回结果的 ticket 标识列表。
        pending: Vec<String>,
    },
    /// 已得到最终答复，等待交付一次 `Done` 步骤。
    Completed,
    /// 运行已被用户或调度器取消。
    Cancelled,
    /// 运行因预算或策略失败终止。
    Failed {
        /// 面向诊断的失败原因，不得包含密钥或敏感内容。
        reason: String,
    },
}

impl RunPhase {
    /// 返回稳定的阶段名，仅用于错误诊断，不参与协议持久化格式。
    fn name(&self) -> &'static str {
        match self {
            Self::Ready => PHASE_READY,
            Self::AwaitingModel { .. } => PHASE_AWAITING_MODEL,
            Self::ToolsReady { .. } => PHASE_TOOLS_READY,
            Self::AwaitingToolResults { .. } => PHASE_AWAITING_TOOL_RESULTS,
            Self::Completed => PHASE_COMPLETED,
            Self::Cancelled => PHASE_CANCELLED,
            Self::Failed { .. } => PHASE_FAILED,
        }
    }
}

const PHASE_READY: &str = "ready";
const PHASE_AWAITING_MODEL: &str = "awaiting_model";
const PHASE_TOOLS_READY: &str = "tools_ready";
const PHASE_AWAITING_TOOL_RESULTS: &str = "awaiting_tool_results";
const PHASE_COMPLETED: &str = "completed";
const PHASE_CANCELLED: &str = "cancelled";
const PHASE_FAILED: &str = "failed";

/// 可序列化、无 IO 的 Agent 运行状态机。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    config: AgentRunConfig,
    model_calls: u32,
    phase: RunPhase,
    final_response: Option<String>,
    #[serde(default)]
    done_emitted: bool,
}

impl AgentRun {
    /// 创建处于 `Ready` 阶段的新运行。
    pub fn new(config: AgentRunConfig) -> Self {
        Self {
            config,
            model_calls: 0,
            phase: RunPhase::Ready,
            final_response: None,
            done_emitted: false,
        }
    }

    /// 返回本次运行的不可变配置。
    pub fn config(&self) -> &AgentRunConfig {
        &self.config
    }

    /// 返回当前阶段，供 driver 与持久化层观察。
    pub fn phase(&self) -> &RunPhase {
        &self.phase
    }

    /// 返回本次运行已经消耗的模型调用次数。
    pub fn model_calls(&self) -> u32 {
        self.model_calls
    }

    /// 推进状态机并返回下一步动作。
    ///
    /// - `Ready` 会校验预算并产生 `CallModel`；
    /// - `ToolsReady` 会把 ticket 转为等待结果并产生 `CallTools`；
    /// - `Completed` 只交付一次 `Done`，重复读取返回 `AlreadyCompleted`。
    pub fn next_step(&mut self) -> Result<AgentRunStep, AgentRunError> {
        match &self.phase {
            RunPhase::Ready => {
                // 预算检查发生在进入模型等待前，避免发出无法收敛的模型请求。
                if self.model_calls >= self.config.max_model_calls {
                    let reason = format!("模型调用预算已耗尽，共 {} 次", self.model_calls);
                    self.phase = RunPhase::Failed {
                        reason: reason.clone(),
                    };
                    return Err(AgentRunError::StepBudgetExhausted {
                        max_model_calls: self.config.max_model_calls,
                    });
                }
                self.model_calls = self.model_calls.saturating_add(1);
                let step = self.model_calls;
                self.phase = RunPhase::AwaitingModel { step };
                Ok(AgentRunStep::CallModel { step })
            }
            RunPhase::ToolsReady { tickets } => {
                // 先克隆 ticket 并记录 pending 集合，再切换到等待结果阶段，
                // 防止重复调用 next_step 时同一批 ticket 被执行两次。
                let tickets = tickets.clone();
                let pending = tickets.iter().map(|ticket| ticket.id.clone()).collect();
                self.phase = RunPhase::AwaitingToolResults { pending };
                Ok(AgentRunStep::CallTools { tickets })
            }
            RunPhase::Completed => {
                if self.done_emitted {
                    return Err(AgentRunError::AlreadyCompleted);
                }
                let final_response =
                    self.final_response
                        .clone()
                        .ok_or(AgentRunError::InternalInvariant(
                            "completed 阶段缺少 final_response",
                        ))?;
                self.done_emitted = true;
                Ok(AgentRunStep::Done { final_response })
            }
            RunPhase::Cancelled => Err(AgentRunError::Cancelled),
            RunPhase::Failed { reason } => Err(AgentRunError::Failed {
                reason: reason.clone(),
            }),
            phase => Err(AgentRunError::InvalidTransition {
                phase: phase.name(),
            }),
        }
    }

    /// 记录模型在本轮返回的 tool ticket 或最终答复。
    ///
    /// 校验在任何状态写入前完成，失败时保持 `AwaitingModel` 不变，
    /// 使 driver 可以把错误返回给调用方而不会污染运行状态。
    pub fn record_model_response(
        &mut self,
        tickets: Vec<ToolTicket>,
        final_response: Option<String>,
    ) -> Result<(), AgentRunError> {
        if !matches!(self.phase, RunPhase::AwaitingModel { .. }) {
            return Err(AgentRunError::InvalidTransition {
                phase: self.phase.name(),
            });
        }

        if tickets.is_empty() && final_response.is_none() {
            return Err(AgentRunError::InvalidModelResponse(
                "模型响应必须包含工具 ticket 或最终答复",
            ));
        }
        if !tickets.is_empty() && final_response.is_some() {
            return Err(AgentRunError::InvalidModelResponse(
                "模型响应不能同时包含工具 ticket 与最终答复",
            ));
        }

        if let Some(final_response) = final_response {
            self.final_response = Some(final_response);
            self.phase = RunPhase::Completed;
            self.done_emitted = false;
            return Ok(());
        }

        // 先完成整批 ticket 的归属与唯一性校验，全部通过后再写入
        // ToolsReady，保证非法响应不会留下半更新状态。
        let mut ids = BTreeSet::new();
        for ticket in &tickets {
            if ticket.run_id != self.config.run_id {
                return Err(AgentRunError::TicketRunMismatch {
                    ticket_id: ticket.id.clone(),
                    expected: self.config.run_id.clone(),
                    actual: ticket.run_id.clone(),
                });
            }
            if !ids.insert(ticket.id.clone()) {
                return Err(AgentRunError::DuplicateTicket(ticket.id.clone()));
            }
        }

        self.phase = RunPhase::ToolsReady { tickets };
        Ok(())
    }

    /// 记录一个工具结果；全部 pending ticket 完成后回到 `Ready`。
    pub fn record_tool_result(&mut self, result: ToolResult) -> Result<(), AgentRunError> {
        let RunPhase::AwaitingToolResults { pending } = &mut self.phase else {
            return Err(AgentRunError::InvalidTransition {
                phase: self.phase.name(),
            });
        };

        let Some(index) = pending
            .iter()
            .position(|ticket_id| ticket_id == &result.ticket_id)
        else {
            return Err(AgentRunError::UnknownTicket(result.ticket_id));
        };
        pending.remove(index);

        if pending.is_empty() {
            self.phase = RunPhase::Ready;
        }
        Ok(())
    }

    /// 取消尚未完成的运行；对已取消状态幂等。
    pub fn cancel(&mut self) -> Result<(), AgentRunError> {
        match self.phase {
            RunPhase::Completed => Err(AgentRunError::AlreadyCompleted),
            RunPhase::Failed { ref reason } => Err(AgentRunError::Failed {
                reason: reason.clone(),
            }),
            RunPhase::Cancelled => Ok(()),
            _ => {
                self.phase = RunPhase::Cancelled;
                Ok(())
            }
        }
    }
}

/// `AgentRun` 状态迁移与 ticket 校验错误。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgentRunError {
    /// 当前阶段不允许该操作。
    #[error("当前阶段 {phase} 不允许该状态迁移")]
    InvalidTransition {
        /// 发生错误时的阶段名称。
        phase: &'static str,
    },
    /// ticket 属于另一个 run。
    #[error("ticket {ticket_id} 属于 run {actual}，期望 {expected}")]
    TicketRunMismatch {
        /// 出错的 ticket 标识。
        ticket_id: String,
        /// 状态机所属 run。
        expected: String,
        /// ticket 实际声明的 run。
        actual: String,
    },
    /// 同一批 ticket 中出现重复标识。
    #[error("重复的 ticket 标识：{0}")]
    DuplicateTicket(String),
    /// 工具结果引用了不在 pending 集合中的 ticket。
    #[error("未知的 ticket 标识：{0}")]
    UnknownTicket(String),
    /// 模型调用次数达到配置预算。
    #[error("模型调用预算已耗尽：{max_model_calls}")]
    StepBudgetExhausted {
        /// 配置的最大模型调用次数。
        max_model_calls: u32,
    },
    /// 模型响应缺少必要结果或同时携带互斥结果。
    #[error("模型响应无效：{0}")]
    InvalidModelResponse(&'static str),
    /// 运行已被取消。
    #[error("运行已取消")]
    Cancelled,
    /// 运行因内部策略失败终止。
    #[error("运行失败：{reason}")]
    Failed {
        /// 失败原因。
        reason: String,
    },
    /// 运行已完成，不能再次交付 `Done` 或取消。
    #[error("运行已完成")]
    AlreadyCompleted,
    /// 状态机内部不变量被破坏。
    #[error("内部不变量被破坏：{0}")]
    InternalInvariant(&'static str),
}
