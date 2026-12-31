//! 工具结果持久化：工具消息、`ToolCallCompleted` 与 Run 快照同事务提交。

use oc_protocol::EventKind;

use crate::domain::models::{MessageDraft, RunSnapshot};
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;

use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(super) async fn persist_tool_result(
        &self,
        draft: MessageDraft,
        snapshot: RunSnapshot,
        event: serde_json::Value,
    ) -> Result<(), HarnessError> {
        let session_id = draft.session_id.clone();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                repos.messages.append_message(draft).await?;
                repos
                    .events
                    .append_event(&session_id, EventKind::ToolCallCompleted, event)
                    .await?;
                repos.run_snapshots.save(snapshot).await?;
                Ok(())
            },
        )
        .await
    }
}
