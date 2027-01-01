//! 默认事件触发服务：规则校验、冷却 CAS、消息注入与会话唤醒。

use std::sync::Arc;

use oc_protocol::MessageRole;

use crate::domain::models::MessageDraft;
use crate::domain::repositories::{Repositories, WakeSource};
use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::hooks::HookEvent;
use crate::harness::session_runner::SessionRunner;

use super::ports::{EventTriggerFuture, EventTriggerService};
use super::types::{
    DEFAULT_EVENT_TRIGGER_COOLDOWN_MS, EventTrigger, EventTriggerCreateRequest, EventTriggerError,
    MAX_EVENT_TRIGGER_COOLDOWN_MS, MAX_EVENT_TRIGGER_NAME_CHARS, MAX_EVENT_TRIGGER_PROMPT_CHARS,
    MAX_EVENT_TRIGGERS_PER_SESSION,
};

/// 默认事件触发服务实现。
pub struct DefaultEventTriggerService {
    repositories: Repositories,
    session_runner: Arc<dyn SessionRunner>,
    clock: Arc<dyn Clock>,
    ids: Arc<dyn IdGenerator>,
}

impl DefaultEventTriggerService {
    /// 使用仓储、会话调度器、时钟与标识生成器创建服务。
    pub fn new(
        repositories: Repositories,
        session_runner: Arc<dyn SessionRunner>,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            repositories,
            session_runner,
            clock,
            ids,
        }
    }

    async fn create_inner(
        &self,
        request: EventTriggerCreateRequest,
    ) -> Result<EventTrigger, EventTriggerError> {
        if self
            .repositories
            .sessions
            .get_session(&request.session_id)
            .await?
            .is_none()
        {
            return Err(EventTriggerError::SessionNotFound(request.session_id));
        }
        let event = HookEvent::parse(&request.event_name).ok_or_else(|| {
            EventTriggerError::InvalidRequest(format!("未知 Hook 事件名：{}", request.event_name))
        })?;
        let event_name = event.as_str().to_owned();
        let prompt = request.prompt;
        if prompt.trim().is_empty() {
            return Err(EventTriggerError::InvalidRequest(
                "提示词不能为空".to_owned(),
            ));
        }
        if prompt.chars().count() > MAX_EVENT_TRIGGER_PROMPT_CHARS {
            return Err(EventTriggerError::InvalidRequest(format!(
                "提示词不能超过 {MAX_EVENT_TRIGGER_PROMPT_CHARS} 个字符"
            )));
        }
        if prompt.contains('\0') {
            return Err(EventTriggerError::InvalidRequest(
                "提示词不能包含 NUL 字符".to_owned(),
            ));
        }
        let name = match request.name.and_then(|value| {
            let trimmed = value.trim().to_owned();
            (!trimmed.is_empty()).then_some(trimmed)
        }) {
            Some(name) => {
                if name.chars().count() > MAX_EVENT_TRIGGER_NAME_CHARS {
                    return Err(EventTriggerError::InvalidRequest(format!(
                        "名称不能超过 {MAX_EVENT_TRIGGER_NAME_CHARS} 个字符"
                    )));
                }
                name
            }
            None => format!("事件触发-{event_name}"),
        };
        let cooldown_ms = request
            .cooldown_ms
            .unwrap_or(DEFAULT_EVENT_TRIGGER_COOLDOWN_MS);
        if cooldown_ms > MAX_EVENT_TRIGGER_COOLDOWN_MS {
            return Err(EventTriggerError::InvalidRequest(format!(
                "cooldown_ms 不能超过 {MAX_EVENT_TRIGGER_COOLDOWN_MS}"
            )));
        }
        let existing = self
            .repositories
            .event_triggers
            .list(&request.session_id)
            .await?;
        if existing.len() >= MAX_EVENT_TRIGGERS_PER_SESSION {
            return Err(EventTriggerError::TooManyTriggers(
                MAX_EVENT_TRIGGERS_PER_SESSION,
            ));
        }
        let now = self.clock.now_ms();
        let trigger = EventTrigger {
            id: self.ids.new_id(),
            session_id: request.session_id,
            name,
            event_name,
            prompt,
            cooldown_ms,
            enabled: request.enabled.unwrap_or(true),
            last_fired_at_ms: None,
            created_at_ms: now,
            updated_at_ms: now,
        };
        Ok(self.repositories.event_triggers.create(trigger).await?)
    }

    async fn dispatch_inner(
        &self,
        session_id: &str,
        event_name: &str,
    ) -> Result<usize, EventTriggerError> {
        let Some(event) = HookEvent::parse(event_name) else {
            return Ok(0);
        };
        let triggers = self
            .repositories
            .event_triggers
            .list_enabled_for_event(session_id, event.as_str())
            .await?;
        if triggers.is_empty() {
            return Ok(0);
        }
        let now = self.clock.now_ms();
        let mut fired = 0_usize;
        for trigger in triggers {
            if !self
                .repositories
                .event_triggers
                .claim_fire(&trigger.id, now, trigger.cooldown_ms)
                .await?
            {
                continue;
            }
            let injected = render_injected(&trigger);
            self.repositories
                .messages
                .append_message(MessageDraft::text(session_id, MessageRole::User, injected))
                .await?;
            self.repositories
                .session_runner
                .mark_wake(session_id, WakeSource::Event, now)
                .await?;
            self.session_runner
                .request_wake(session_id, WakeSource::Event);
            fired += 1;
        }
        Ok(fired)
    }
}

fn render_injected(trigger: &EventTrigger) -> String {
    format!(
        "<event-trigger id=\"{}\" name=\"{}\" event=\"{}\">\n{}\n</event-trigger>",
        trigger.id, trigger.name, trigger.event_name, trigger.prompt
    )
}

impl EventTriggerService for DefaultEventTriggerService {
    fn create(
        &self,
        request: EventTriggerCreateRequest,
    ) -> EventTriggerFuture<'_, Result<EventTrigger, EventTriggerError>> {
        Box::pin(async move { self.create_inner(request).await })
    }

    fn list(
        &self,
        session_id: &str,
    ) -> EventTriggerFuture<'_, Result<Vec<EventTrigger>, EventTriggerError>> {
        let session_id = session_id.to_owned();
        Box::pin(async move { Ok(self.repositories.event_triggers.list(&session_id).await?) })
    }

    fn delete(
        &self,
        session_id: &str,
        trigger_id: &str,
    ) -> EventTriggerFuture<'_, Result<bool, EventTriggerError>> {
        let session_id = session_id.to_owned();
        let trigger_id = trigger_id.to_owned();
        Box::pin(async move {
            Ok(self
                .repositories
                .event_triggers
                .delete(&session_id, &trigger_id)
                .await?)
        })
    }

    fn dispatch_event(
        &self,
        session_id: &str,
        event_name: &str,
    ) -> EventTriggerFuture<'_, Result<usize, EventTriggerError>> {
        let session_id = session_id.to_owned();
        let event_name = event_name.to_owned();
        Box::pin(async move { self.dispatch_inner(&session_id, &event_name).await })
    }
}
