//! Agent Loop 主循环与 turn 完成收尾。

use std::path::PathBuf;
use std::sync::Arc;

use oc_agent::AgentRun;
use oc_protocol::{AgentRunStep, EventKind, Session, TurnResultStatus, TurnStartResult};
use serde_json::json;
use tokio::sync::watch;

use crate::constants::event_payload;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderToolCall;
use crate::harness::recovery::RecoveryState;
use crate::harness::settings::HarnessSettings;
use crate::harness::tools::ToolActivation;

use super::state_machine::StateMachineAgentLoop;
use super::types::TurnMeta;

const TURN_COMPLETED_METRIC: &str = "turn.completed";
const HOOK_CONTEXT_HEADER: &str = "\n\n# Harness Hook Context\n";
/// 只读发现原语：技能白名单收窄工具时仍允许发现/加载技能与延迟工具。
const DISCOVERY_TOOLS: [&str; 3] = [
    oc_protocol::tools::LOAD_SKILL,
    oc_protocol::tools::SKILL_SEARCH,
    oc_protocol::tools::TOOL_SEARCH,
];

/// 已加载 Skill 的工具约束作用域。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ActiveSkillScope {
    pub(super) name: String,
    pub(super) allowed_tools: Vec<String>,
    pub(super) model: Option<String>,
}

/// 单次 turn 循环内的共享可变状态。
pub(super) struct LoopState<'a> {
    pub(super) session: &'a Session,
    pub(super) meta: TurnMeta<'a>,
    /// 本步全部 Provider 工具调用；`ToolTicket::call_index` 始终按此列表下标解释。
    /// 执行过程中不得删除元素，否则后续 ticket 的下标会错位。
    pub(super) pending_tool_calls: Vec<ProviderToolCall>,
    /// 本步已完成的调用 id；快照据此过滤未完成项。
    pub(super) completed_tool_calls: Vec<String>,
    /// UserPromptSubmit Hook 注入的附加上下文。
    pub(super) hook_context: Vec<String>,
    /// 本 turn 生效的工作目录（会话 cwd 或 worktree cwd 覆盖）。
    pub(super) cwd: PathBuf,
    /// 本 turn 开始时捕获的设置快照；整个 turn 内保持不变。
    pub(super) settings: Arc<HarnessSettings>,
    /// 本 turn 的错误恢复状态。
    pub(super) recovery: RecoveryState,
    /// 本 turn 生效的模式/画像工具白名单；`None` 表示不限制。
    pub(super) allowed_tools: Option<Vec<String>>,
    /// 本 turn 工具访问过的子目录集合，用于按需加载嵌套指令文件。
    pub(super) instruction_dirs: std::collections::BTreeSet<PathBuf>,
    /// 本 turn 瞬时事件序号（仅排序/去重，不落库）。
    pub(super) transient_seq: u64,
    /// 本轮已加载的 Skill；用于收窄模型可见工具与执行前校验。
    pub(super) active_skills: Vec<ActiveSkillScope>,
    /// 本 turn 的延迟工具激活集合；turn 结束自动释放（方案 B，不持久化）。
    pub(super) tool_activation: Arc<dyn ToolActivation>,
    /// 本 turn 已执行的非 `get_goal` 工具调用数；用于目标无进展判定。
    pub(super) progress_tool_calls: u32,
}

impl LoopState<'_> {
    /// 当前生效模型：恢复 fallback 已切换时以 fallback 为准，否则最近加载的 Skill 覆盖优先。
    ///
    /// 不变量：技能覆盖模型失败并触发 fallback 后，不得再被技能覆盖切回已失败模型，
    /// 否则恢复策略会在同一失败模型上反复重试。
    pub(super) fn effective_model(&self) -> &str {
        if self.recovery.switched_model() {
            return self.recovery.model();
        }
        self.active_skills
            .iter()
            .rev()
            .find_map(|skill| skill.model.as_deref())
            .unwrap_or_else(|| self.recovery.model())
    }

    /// 组装本模型步生效的系统提示词：装配结果 + Hook 注入上下文。
    pub(super) fn system_prompt(&self, base: &str) -> String {
        let mut prompt = base.to_owned();
        for context in &self.hook_context {
            prompt.push_str(HOOK_CONTEXT_HEADER);
            prompt.push_str(context);
        }
        prompt
    }

    /// 计算本轮生效的工具白名单：模式/画像白名单 ∩ 已加载 Skill 白名单并集。
    ///
    /// 发现原语（`load_skill`/`skill_search`/`tool_search`）始终保留；它们只读，
    /// 且搜索结果仍按本白名单过滤，不会暴露白名单外的工具或技能正文。
    pub(super) fn effective_allowed_tools(&self) -> Option<Vec<String>> {
        let restricted: Vec<&ActiveSkillScope> = self
            .active_skills
            .iter()
            .filter(|skill| !skill.allowed_tools.is_empty())
            .collect();
        if restricted.is_empty() {
            return self.allowed_tools.clone();
        }
        let mut allowed: std::collections::BTreeSet<String> = restricted
            .iter()
            .flat_map(|skill| skill.allowed_tools.iter().cloned())
            .collect();
        for tool in DISCOVERY_TOOLS {
            allowed.insert(tool.to_owned());
        }
        if let Some(mode_allowed) = &self.allowed_tools {
            allowed.retain(|tool| {
                mode_allowed.contains(tool) || DISCOVERY_TOOLS.contains(&tool.as_str())
            });
        }
        Some(allowed.into_iter().collect())
    }
}

impl StateMachineAgentLoop {
    pub(super) async fn run_loop(
        &self,
        state: &mut LoopState<'_>,
        run: &mut AgentRun,
        cancel: watch::Receiver<bool>,
    ) -> Result<TurnStartResult, HarnessError> {
        let mut stop_hook_active = false;
        let mut stop_continuations = 0_u32;
        loop {
            if *cancel.borrow() {
                return Err(HarnessError::Cancelled);
            }
            self.budget
                .check_wall_time(state.meta.run_id, self.clock.now_ms())?;
            match run.next_step()? {
                AgentRunStep::CallModel { .. } => {
                    self.model_step(state, run, cancel.clone()).await?;
                }
                AgentRunStep::CallTools { tickets } => {
                    self.tool_step(state, run, tickets, cancel.clone()).await?;
                }
                AgentRunStep::Done { final_response } => {
                    if let Some(feedback) = self
                        .stop_hook_feedback(
                            state,
                            &final_response,
                            stop_hook_active,
                            stop_continuations,
                        )
                        .await
                    {
                        stop_continuations = stop_continuations.saturating_add(1);
                        self.deliver_stop_feedback(state, stop_continuations, &feedback)
                            .await?;
                        run.continue_after_stop_hook()?;
                        stop_hook_active = true;
                        let snapshot = self.build_snapshot(state.meta, run, Vec::new());
                        self.save_snapshot(snapshot).await?;
                        continue;
                    }
                    if state.settings.memory.auto_extract_enabled {
                        match self.messages.list_messages(&state.session.id).await {
                            Ok(messages) => {
                                self.extract_turn_memories(state, &messages, cancel.clone())
                                    .await;
                            }
                            Err(error) => {
                                tracing::warn!(error = %error, "读取消息失败，跳过自动记忆提炼");
                            }
                        }
                    }
                    return self.complete_turn(state, run, final_response).await;
                }
            }
        }
    }

    async fn complete_turn(
        &self,
        state: &LoopState<'_>,
        run: &AgentRun,
        final_response: String,
    ) -> Result<TurnStartResult, HarnessError> {
        let payload = json!({
            event_payload::RUN_ID: state.meta.run_id,
            event_payload::TURN_ID: state.meta.turn_id,
            event_payload::CONTENT: final_response.as_str(),
            event_payload::MODEL_CALLS: run.model_calls(),
        });
        let snapshot = self
            .build_snapshot(state.meta, run, Vec::new())
            .finish(None, self.clock.now_ms());
        let session_id = state.session.id.as_str();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos
                    .events
                    .append_event(session_id, EventKind::TurnCompleted, payload)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await?;
        self.telemetry.counter(TURN_COMPLETED_METRIC, 1, &[]);
        Ok(TurnStartResult {
            run_id: state.meta.run_id.to_owned(),
            turn_id: state.meta.turn_id.to_owned(),
            status: TurnResultStatus::Completed,
            final_response,
            model_calls: run.model_calls(),
        })
    }
}
