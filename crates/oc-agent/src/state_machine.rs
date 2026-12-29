//! `AgentRun` 状态机实现：纯决策、无 IO、可序列化恢复。

use std::collections::BTreeSet;

use oc_protocol::{AgentRunStep, ToolTicket};
use serde::{Deserialize, Serialize};

use crate::error::AgentRunError;
use crate::settings::AgentRunConfig;
use crate::types::{RunPhase, ToolResult};

/// 可序列化、无 IO 的 Agent 运行状态机。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentRun {
    config: AgentRunConfig,
    model_calls: u32,
    phase: RunPhase,
    final_response: Option<String>,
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
            RunPhase::Ready => self.start_model_step(),
            RunPhase::ToolsReady { tickets } => {
                // 先克隆 ticket 并记录 pending 集合，再切换到等待结果阶段，
                // 防止重复调用 next_step 时同一批 ticket 被执行两次。
                let tickets = tickets.clone();
                let pending = tickets.iter().map(|ticket| ticket.id.clone()).collect();
                self.phase = RunPhase::AwaitingToolResults { pending };
                Ok(AgentRunStep::CallTools { tickets })
            }
            RunPhase::Completed => self.emit_done(),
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
        validate_model_response(&tickets, final_response.as_ref())?;
        if let Some(final_response) = final_response {
            self.final_response = Some(final_response);
            self.phase = RunPhase::Completed;
            self.done_emitted = false;
            return Ok(());
        }
        // 先完成整批 ticket 的归属与唯一性校验，全部通过后再写入
        // ToolsReady，保证非法响应不会留下半更新状态。
        validate_tickets(&self.config.run_id, &tickets)?;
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

    /// Stop Hook 要求续跑：把已停在 `Completed` 的运行重新打开为 `Ready`。
    ///
    /// 仅允许在 `Completed` 阶段调用；保留 `model_calls` 计数，因此续跑仍受
    /// 模型调用次数预算约束。driver 在 `Done` 交付之后、对外返回结果之前评估
    /// Stop Hook，因此已交付 `Done` 的已完成运行也允许重新打开。
    pub fn continue_after_stop_hook(&mut self) -> Result<(), AgentRunError> {
        if !matches!(self.phase, RunPhase::Completed) {
            return Err(AgentRunError::InvalidTransition {
                phase: self.phase.name(),
            });
        }
        self.final_response = None;
        self.done_emitted = false;
        self.phase = RunPhase::Ready;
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

    fn start_model_step(&mut self) -> Result<AgentRunStep, AgentRunError> {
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

    fn emit_done(&mut self) -> Result<AgentRunStep, AgentRunError> {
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
}

fn validate_model_response(
    tickets: &[ToolTicket],
    final_response: Option<&String>,
) -> Result<(), AgentRunError> {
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
    Ok(())
}

fn validate_tickets(run_id: &str, tickets: &[ToolTicket]) -> Result<(), AgentRunError> {
    let mut ids = BTreeSet::new();
    for ticket in tickets {
        if ticket.run_id != run_id {
            return Err(AgentRunError::TicketRunMismatch {
                ticket_id: ticket.id.clone(),
                expected: run_id.to_owned(),
                actual: ticket.run_id.clone(),
            });
        }
        if !ids.insert(ticket.id.clone()) {
            return Err(AgentRunError::DuplicateTicket(ticket.id.clone()));
        }
    }
    Ok(())
}
