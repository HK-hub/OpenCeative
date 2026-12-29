//! Turn 完成后的长期记忆自动提炼：失败只记录，不改变 turn 结果。

use oc_protocol::MessageNode;
use tokio::sync::watch;

use crate::domain::models::ModelCallKind;
use crate::harness::memory::{MemoryExtractionInput, MemoryExtractor};

use super::loop_runner::LoopState;
use super::state_machine::StateMachineAgentLoop;
use super::support::usage_update;

const MEMORY_EXTRACTED_METRIC: &str = "memory.auto_extract.drafts";

impl StateMachineAgentLoop {
    /// 在 turn 正常完成前提炼并写入长期记忆；任何失败都被隔离。
    pub(super) async fn extract_turn_memories(
        &self,
        state: &LoopState<'_>,
        messages: &[MessageNode],
        cancel: watch::Receiver<bool>,
    ) {
        if !state.settings.memory.auto_extract_enabled {
            return;
        }
        let model = state.recovery.model().to_owned();
        let remaining = match self.remaining_wall_time(state.meta.run_id) {
            Ok(remaining) => remaining,
            Err(error) => {
                tracing::debug!(error = %error, "跳过记忆提炼：剩余墙钟时间不足");
                return;
            }
        };
        let extractor: std::sync::Arc<dyn MemoryExtractor> =
            std::sync::Arc::clone(&self.memory_extractor);
        let session_id = state.session.id.clone();
        let project_scope_id = state.session.cwd.clone();
        let model_for_call = model.clone();
        let canceled = cancel.clone();
        let future = async move {
            extractor
                .extract(MemoryExtractionInput {
                    session_id: &session_id,
                    project_scope_id: &project_scope_id,
                    model: &model_for_call,
                    messages,
                    cancel: canceled,
                })
                .await
        };
        let outcome = match tokio::time::timeout(remaining, future).await {
            Ok(Ok(outcome)) => outcome,
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "记忆自动提炼失败，已跳过");
                return;
            }
            Err(_) => {
                tracing::warn!("记忆自动提炼超时，已跳过");
                return;
            }
        };
        if let Ok(estimate) = self
            .record_model_cost(
                state,
                ModelCallKind::MemoryExtraction,
                &outcome.model,
                outcome.usage,
                outcome.latency_ms,
            )
            .await
            && let Err(error) = self.budget.record_model_usage(
                state.meta.run_id,
                usage_update(outcome.usage, estimate.total_cost_micros),
            )
        {
            tracing::debug!(error = %error, "记忆提炼用量超出预算，仍保留已生成草稿");
        }
        let limit = state.settings.memory.auto_extract_max_items;
        let mut written = 0_u64;
        for draft in outcome.drafts.into_iter().take(limit) {
            match self.memory_store.upsert(draft).await {
                Ok(_) => written = written.saturating_add(1),
                Err(error) => tracing::warn!(error = %error, "自动提炼记忆写入失败"),
            }
        }
        if written > 0 {
            self.telemetry
                .counter(MEMORY_EXTRACTED_METRIC, written, &[]);
        }
    }
}
