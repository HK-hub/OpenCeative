//! 模型上下文加载：消息裁剪、压缩血统、可见工具筛选与记忆/技能/指令快照。

use std::collections::BTreeSet;
use std::sync::Arc;

use oc_protocol::MessageNode;

use crate::harness::context::prune_tool_results;
use crate::harness::error::HarnessError;
use crate::harness::goal::is_goal_tool;
use crate::harness::provider::ToolDefinition;
use crate::harness::tools::{StepToolCatalog, ToolExposurePolicy, select_visible_tools};

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::ModelContext;

impl StateMachineAgentLoop {
    pub(super) async fn load_model_context(
        &self,
        state: &LoopState<'_>,
    ) -> Result<ModelContext, HarnessError> {
        let messages = self.load_model_messages(state).await?;
        let active_head = messages.last().map(|message| message.id.clone());
        let compaction = match active_head.as_deref() {
            Some(head) => {
                self.compactions
                    .latest_for_head(&state.session.id, Some(head))
                    .await?
            }
            None => None,
        };
        let (tools, deferred_tool_count, tool_catalog) = self.load_visible_tools(state)?;
        let memory = self.recall_memory(state, &messages).await;
        let skill_index = self.recall_skills(state, &messages).await;
        let instructions = self.recall_instructions(state).await;
        let environment = self.snapshot_environment(state).await;
        let todos = self.todos.list(&state.session.id).await?;
        let goal = if state.settings.goal.enabled {
            self.goals.get(&state.session.id).await.map_err(|error| {
                tracing::warn!(session_id = %state.session.id, error = %error, "读取会话目标失败");
                HarnessError::Internal("读取会话目标失败".to_owned())
            })?
        } else {
            None
        };
        Ok(ModelContext {
            messages,
            compaction,
            tools,
            tool_catalog,
            deferred_tool_count,
            memory,
            skills: skill_index.skills,
            omitted_skills: skill_index.omitted,
            instructions,
            environment,
            todos,
            goal,
        })
    }

    /// 按模式/画像白名单与延迟策略筛选当前模型可见工具。
    fn load_visible_tools(
        &self,
        state: &LoopState<'_>,
    ) -> Result<(Vec<ToolDefinition>, usize, Arc<StepToolCatalog>), HarnessError> {
        let allowed = state
            .effective_allowed_tools()
            .map(|names| names.into_iter().collect::<BTreeSet<_>>());
        let top_level =
            state.session.parent_session_id.is_none() && state.session.delegation_depth == 0;
        let question_enabled = state.settings.question.enabled;
        let goal_enabled = top_level && state.settings.goal.enabled;
        let snapshot = StepToolCatalog::capture(self.tools.as_ref()).filter(|entry| {
            allowed
                .as_ref()
                .is_none_or(|names| names.contains(&entry.definition.name))
                && (question_enabled
                    || entry.definition.name != oc_protocol::tools::ASK_USER_QUESTION)
                && (goal_enabled || !is_goal_tool(&entry.definition.name))
        });
        let entries = snapshot.entries().to_vec();
        let policy = ToolExposurePolicy::from_settings(&state.settings.tool_search)
            .map_err(|error| HarnessError::ToolSetup(error.to_string()))?;
        let (tools, deferred) =
            select_visible_tools(entries, &policy, state.tool_activation.as_ref());
        Ok((tools, deferred, Arc::new(snapshot)))
    }

    pub(super) async fn load_model_messages(
        &self,
        state: &LoopState<'_>,
    ) -> Result<Vec<MessageNode>, HarnessError> {
        let mut messages = self.messages.list_messages(&state.session.id).await?;
        prune_tool_results(
            &mut messages,
            state.settings.tool_result_keep_recent,
            state.settings.tool_result_prune_chars,
        );
        Ok(messages)
    }
}
