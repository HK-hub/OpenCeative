//! 活动 turn 的安全边界 steer 投递：全部工具结果持久化后、下一次模型调用前。

use oc_protocol::{EventKind, MessageRole};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::with_unit_of_work;
use crate::harness::error::HarnessError;

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(in crate::harness::driver) async fn deliver_boundary_steers(
        &self,
        state: &LoopState<'_>,
    ) -> Result<(), HarnessError> {
        let session_id = state.session.id.clone();
        let turn_id = state.meta.turn_id.to_owned();
        let now = self.clock.now_ms();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                let items = repos.inbox.list_boundary_steers(&session_id).await?;
                for item in items {
                    let draft = MessageDraft::text(
                        session_id.clone(),
                        MessageRole::User,
                        item.content.clone(),
                    )
                    .with_attachments(item.attachments.clone());
                    let message = repos.messages.append_message(draft).await?;
                    if !repos
                        .inbox
                        .mark_delivered(&session_id, &item.id, &message.id, &turn_id, now)
                        .await?
                    {
                        return Err(HarnessError::Internal(
                            "steer 消息在投递前已离开 pending 状态".to_owned(),
                        ));
                    }
                    repos
                        .events
                        .append_event(
                            &session_id,
                            EventKind::InboxDelivered,
                            json!({
                                event_payload::ITEM_ID: item.id,
                                event_payload::MESSAGE_ID: message.id,
                                event_payload::TURN_ID: turn_id,
                                event_payload::DELIVERY: item.delivery.as_str(),
                                event_payload::PRIORITY: item.priority.as_str(),
                            }),
                        )
                        .await?;
                }
                Ok(())
            },
        )
        .await
    }
}
