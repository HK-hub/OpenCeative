//! 默认 Inbox 应用服务：授权、查询、恢复与命令入口。

mod mutations;
mod send_now;
pub(super) mod support;

use std::sync::Arc;

use oc_protocol::{
    InboxCancelParams, InboxCancelResult, InboxEditParams, InboxEditResult, InboxEnqueueParams,
    InboxEnqueueResult, InboxListResult, InboxReorderParams, InboxReorderResult, InboxResumeParams,
    InboxResumeResult, InboxSendNowParams, InboxSendNowResult, InboxSteerParams, InboxSteerResult,
    MessageAttachment,
};

use crate::domain::repositories::{InboxPauseReason, Repositories, WakeSource, with_unit_of_work};
use crate::harness::clock::Clock;
use crate::harness::driver::TurnRegistry;
use crate::harness::session_runner::SessionRunner;
use crate::harness::session_scope::SessionSettingsResolver;
use crate::harness::settings::{HarnessSettings, SettingsProvider};

use super::error::InboxError;
use super::ports::{InboxFuture, InboxService};
use support::{append_resumed_event, item_dto, pause_dto, pause_inbox_if_needed};

/// 默认 Inbox 应用服务。
pub struct DefaultInboxService {
    pub(super) repositories: Repositories,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) settings: Arc<dyn SettingsProvider>,
    pub(super) scope_resolver: Arc<dyn SessionSettingsResolver>,
    pub(super) turns: Arc<TurnRegistry>,
    pub(super) session_runner: Arc<dyn SessionRunner>,
}

/// 默认 Inbox 应用服务的装配依赖。
pub struct InboxServiceDeps {
    /// 仓储集合。
    pub repositories: Repositories,
    /// 时钟。
    pub clock: Arc<dyn Clock>,
    /// 设置提供者。
    pub settings: Arc<dyn SettingsProvider>,
    /// 会话作用域设置解析器。
    pub scope_resolver: Arc<dyn SessionSettingsResolver>,
    /// turn 协调器。
    pub turns: Arc<TurnRegistry>,
    /// 统一会话调度器。
    pub session_runner: Arc<dyn SessionRunner>,
}

impl DefaultInboxService {
    /// 使用装配依赖创建默认 Inbox 应用服务。
    pub fn new(deps: InboxServiceDeps) -> Self {
        let InboxServiceDeps {
            repositories,
            clock,
            settings,
            scope_resolver,
            turns,
            session_runner,
        } = deps;
        Self {
            repositories,
            clock,
            settings,
            scope_resolver,
            turns,
            session_runner,
        }
    }

    pub(super) async fn authorize(
        &self,
        session_id: &str,
        client_id: &str,
        lease_epoch: u64,
    ) -> Result<(), InboxError> {
        if self
            .repositories
            .controllers
            .validate_controller(session_id, client_id, lease_epoch)
            .await?
        {
            Ok(())
        } else {
            Err(InboxError::Unauthorized)
        }
    }

    pub(super) async fn session_and_settings(
        &self,
        session_id: &str,
    ) -> Result<(oc_protocol::Session, Arc<HarnessSettings>), InboxError> {
        let session = self
            .repositories
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| InboxError::SessionNotFound(session_id.to_owned()))?;
        let resolved = self
            .scope_resolver
            .resolve(&session, self.settings.snapshot())
            .await
            .map_err(|error| InboxError::Settings(error.to_string()))?;
        Ok((session, resolved.settings))
    }

    pub(super) fn validate_content(
        &self,
        settings: &HarnessSettings,
        content: &str,
        attachments: &[MessageAttachment],
    ) -> Result<(), InboxError> {
        if content.trim().is_empty() {
            return Err(InboxError::InvalidArguments("消息内容不能为空".to_owned()));
        }
        if content.chars().count() > settings.inbox.max_content_chars {
            return Err(InboxError::InvalidArguments(format!(
                "消息内容不能超过 {} 个字符",
                settings.inbox.max_content_chars
            )));
        }
        if attachments.len() > settings.inbox.max_attachments {
            return Err(InboxError::InvalidArguments(format!(
                "附件数量不能超过 {}",
                settings.inbox.max_attachments
            )));
        }
        for attachment in attachments {
            attachment
                .validate()
                .map_err(|error| InboxError::InvalidArguments(error.to_string()))?;
        }
        Ok(())
    }

    pub(super) async fn list_result(
        &self,
        session_id: &str,
    ) -> Result<InboxListResult, InboxError> {
        let items = self.repositories.inbox.list_pending(session_id).await?;
        let paused = self.repositories.inbox.inbox_state(session_id).await?;
        Ok(InboxListResult {
            items: items.iter().map(item_dto).collect(),
            paused: paused.as_ref().map(pause_dto),
        })
    }
}

impl InboxService for DefaultInboxService {
    fn list(&self, session_id: &str) -> InboxFuture<'_, Result<InboxListResult, InboxError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { self.list_result(&session_id).await })
    }

    fn enqueue(
        &self,
        params: InboxEnqueueParams,
    ) -> InboxFuture<'_, Result<InboxEnqueueResult, InboxError>> {
        Box::pin(async move { self.enqueue_command(params).await })
    }

    fn edit(
        &self,
        params: InboxEditParams,
    ) -> InboxFuture<'_, Result<InboxEditResult, InboxError>> {
        Box::pin(async move { self.edit_command(params).await })
    }

    fn cancel(
        &self,
        params: InboxCancelParams,
    ) -> InboxFuture<'_, Result<InboxCancelResult, InboxError>> {
        Box::pin(async move { self.cancel_command(params).await })
    }

    fn steer(
        &self,
        params: InboxSteerParams,
    ) -> InboxFuture<'_, Result<InboxSteerResult, InboxError>> {
        Box::pin(async move { self.steer_command(params).await })
    }

    fn reorder(
        &self,
        params: InboxReorderParams,
    ) -> InboxFuture<'_, Result<InboxReorderResult, InboxError>> {
        Box::pin(async move { self.reorder_command(params).await })
    }

    fn send_now(
        &self,
        params: InboxSendNowParams,
    ) -> InboxFuture<'_, Result<InboxSendNowResult, InboxError>> {
        Box::pin(async move { self.send_now_command(params).await })
    }

    fn resume(
        &self,
        params: InboxResumeParams,
    ) -> InboxFuture<'_, Result<InboxResumeResult, InboxError>> {
        Box::pin(async move {
            self.authorize(&params.session_id, &params.client_id, params.lease_epoch)
                .await?;
            let session_id = params.session_id.clone();
            let now = self.clock.now_ms();
            let pending_count = with_unit_of_work(
                &*self.repositories.unit_of_work,
                async |repos| -> Result<u64, InboxError> {
                    repos.inbox.clear_paused(&session_id, now).await?;
                    let count = repos.inbox.count_pending(&session_id).await?;
                    append_resumed_event(repos, &session_id, count).await?;
                    if count > 0 {
                        repos
                            .session_runner
                            .mark_wake(&session_id, WakeSource::Inbox, now)
                            .await?;
                    }
                    Ok(count)
                },
            )
            .await?;
            let list = self.list_result(&session_id).await?;
            if pending_count > 0 {
                self.session_runner
                    .request_wake(&session_id, WakeSource::Inbox);
            }
            Ok(InboxResumeResult {
                items: list.items,
                paused: list.paused,
            })
        })
    }

    fn on_controller_claimed(&self, session_id: &str) -> InboxFuture<'_, Result<(), InboxError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let (_session, settings) = self.session_and_settings(&session_id).await?;
            if settings.inbox.auto_start_on_controller_claim {
                self.repositories
                    .session_runner
                    .mark_wake(&session_id, WakeSource::Inbox, self.clock.now_ms())
                    .await?;
                self.session_runner
                    .request_wake(&session_id, WakeSource::Inbox);
            }
            Ok(())
        })
    }

    fn pause_after_user_stop(&self, session_id: &str) -> InboxFuture<'_, Result<(), InboxError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move {
            let now = self.clock.now_ms();
            let session_id = session_id.clone();
            with_unit_of_work(
                &*self.repositories.unit_of_work,
                async |repos| -> Result<(), InboxError> {
                    let _ =
                        pause_inbox_if_needed(repos, &session_id, InboxPauseReason::UserStop, now)
                            .await?;
                    Ok(())
                },
            )
            .await
        })
    }
}
