//! 活动 turn 的安全边界 steer 投递：全部工具结果持久化后、下一次模型调用前。
//!
//! steer 与普通用户输入共用提示词输入解析器；解析在事务外完成，失败时不追加
//! 消息、不标记 Inbox delivered；事务成功后才把显式 Skill 激活注入运行中 LoopState。

use std::path::Path;

use oc_protocol::{EventKind, MessageRole};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::MessageDraft;
use crate::domain::repositories::{InboxItem, with_unit_of_work};
use crate::harness::error::HarnessError;
use crate::harness::prompt_input::ResolvedPromptInput;
use crate::harness::settings::HarnessSettings;

use super::super::loop_runner::LoopState;
use super::super::prompt_input::merge_active_skills;
use super::super::state_machine::StateMachineAgentLoop;

impl StateMachineAgentLoop {
    pub(in crate::harness::driver) async fn deliver_boundary_steers(
        &self,
        state: &mut LoopState<'_>,
    ) -> Result<(), HarnessError> {
        let session_id = state.session.id.clone();
        let turn_id = state.meta.turn_id.to_owned();
        let cwd = state.cwd.clone();
        let additional_dirs = state.additional_dirs.clone();
        let settings = std::sync::Arc::clone(&state.settings);
        let prepared = self
            .resolve_steer_items(&session_id, &cwd, &additional_dirs, &settings)
            .await?;
        if prepared.is_empty() {
            return Ok(());
        }
        self.persist_steers(&session_id, &turn_id, &prepared)
            .await?;
        for (_, resolved) in prepared {
            merge_active_skills(&mut state.active_skills, resolved.skills);
        }
        Ok(())
    }

    async fn resolve_steer_items(
        &self,
        session_id: &str,
        cwd: &Path,
        additional_dirs: &[std::path::PathBuf],
        settings: &HarnessSettings,
    ) -> Result<Vec<(InboxItem, ResolvedPromptInput)>, HarnessError> {
        let items = self.inbox.list_boundary_steers(session_id).await?;
        let mut prepared = Vec::with_capacity(items.len());
        for item in items {
            let resolved = self
                .resolve_prompt_input(
                    cwd,
                    additional_dirs,
                    settings,
                    item.content.clone(),
                    item.attachments.clone(),
                )
                .await?;
            for attachment in &resolved.attachments {
                attachment
                    .validate()
                    .map_err(HarnessError::InvalidAttachment)?;
            }
            prepared.push((item, resolved));
        }
        Ok(prepared)
    }

    async fn persist_steers(
        &self,
        session_id: &str,
        turn_id: &str,
        prepared: &[(InboxItem, ResolvedPromptInput)],
    ) -> Result<(), HarnessError> {
        let now = self.clock.now_ms();
        with_unit_of_work(
            &*self.unit_of_work,
            async |repos| -> Result<(), HarnessError> {
                for (item, resolved) in prepared {
                    let draft = MessageDraft::text(
                        session_id.to_owned(),
                        MessageRole::User,
                        resolved.text.clone(),
                    )
                    .with_attachments(resolved.attachments.clone());
                    let message = repos.messages.append_message(draft).await?;
                    if !repos
                        .inbox
                        .mark_delivered(session_id, &item.id, &message.id, turn_id, now)
                        .await?
                    {
                        return Err(HarnessError::Internal(
                            "steer 消息在投递前已离开 pending 状态".to_owned(),
                        ));
                    }
                    repos
                        .events
                        .append_event(
                            session_id,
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
