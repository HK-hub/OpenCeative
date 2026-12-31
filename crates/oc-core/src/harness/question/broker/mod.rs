//! 跨连接用户提问代理：内存等待者 + SQLite 持久化，支持进程重启后恢复问题。
//!
//! 实时等待时，工具在内存 `oneshot` 上阻塞，解决后直接唤醒；进程重启后
//! 内存等待者丢失，`question.list` 与 `question.respond` 从持久化记录恢复，
//! 回答会补齐原工具调用结果并唤醒会话续跑 turn。

mod ask;
mod events;
mod live;
mod resolve;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use oc_protocol::{MessageRole, PendingQuestion};

use crate::domain::models::MessageDraft;
use crate::domain::repositories::Repositories;
use crate::harness::clock::{Clock, IdGenerator};

use super::error::QuestionError;
use super::types::{QuestionRecord, QuestionStatus};
use live::LiveEntry;

/// 跨连接共享的用户提问代理；`question.respond` 通过它唤醒等待中的工具或恢复会话。
pub struct QuestionBroker {
    live: Mutex<HashMap<String, LiveEntry>>,
    pub(super) repositories: Repositories,
    pub(super) clock: Arc<dyn Clock>,
    pub(super) ids: Arc<dyn IdGenerator>,
}

impl QuestionBroker {
    /// 注入仓储、时钟与标识生成器创建空代理。
    pub fn new(
        repositories: &Repositories,
        clock: Arc<dyn Clock>,
        ids: Arc<dyn IdGenerator>,
    ) -> Self {
        Self {
            live: Mutex::new(HashMap::new()),
            repositories: repositories.clone(),
            clock,
            ids,
        }
    }

    /// 返回当前进程内实时等待的问题组数量，主要用于诊断与测试。
    pub fn pending_count(&self) -> usize {
        self.lock_live().len()
    }

    /// 列出指定会话尚未过期的待回答问题组（按创建时间稳定排序）。
    ///
    /// 顺带关闭已过期记录并追加 `question_resolved(expired)` 事件；
    /// 默认不超时（`expires_at_ms = None`）的记录会一直保留等待用户作答。
    pub async fn list(&self, session_id: &str) -> Result<Vec<PendingQuestion>, QuestionError> {
        let now_ms = self.clock.now_ms();
        let records = self.repositories.questions.list_pending(session_id).await?;
        let mut pending = Vec::with_capacity(records.len());
        for record in records {
            if record
                .expires_at_ms
                .is_some_and(|expires| expires <= now_ms)
            {
                let ensure_tool_result = self.live_snapshot(&record.id).is_none();
                if let Err(error) = self
                    .close_record(&record, QuestionStatus::Expired, now_ms, ensure_tool_result)
                    .await
                {
                    tracing::warn!(error = %error, question_id = %record.id, "清理过期问题失败");
                }
                continue;
            }
            pending.push(PendingQuestion {
                id: record.id,
                session_id: record.session_id,
                questions: record.questions,
                expires_at_ms: record.expires_at_ms,
                created_at_ms: record.created_at_ms,
            });
        }
        Ok(pending)
    }

    /// 关闭指定会话中的全部过期问题；返回实际关闭数量。
    pub async fn expire_overdue(&self) -> Result<usize, QuestionError> {
        let now_ms = self.clock.now_ms();
        let records = self.repositories.questions.list_all_pending().await?;
        let mut expired = 0;
        for record in records {
            let ensure_tool_result = self.live_snapshot(&record.id).is_none();
            if record
                .expires_at_ms
                .is_some_and(|expires| expires <= now_ms)
                && self
                    .close_record(&record, QuestionStatus::Expired, now_ms, ensure_tool_result)
                    .await?
            {
                expired += 1;
            }
        }
        Ok(expired)
    }

    pub(super) async fn close_record(
        &self,
        record: &QuestionRecord,
        status: QuestionStatus,
        now_ms: u64,
        ensure_tool_result: bool,
    ) -> Result<bool, QuestionError> {
        close_pending(
            &self.repositories,
            CloseQuestion {
                session_id: record.session_id.as_str(),
                run_id: record.run_id.as_str(),
                turn_id: record.turn_id.as_str(),
                tool_call_id: record.tool_call_id.as_str(),
                question_id: record.id.as_str(),
                status,
                now_ms,
                ensure_tool_result,
            },
        )
        .await
    }

    fn lock_live(&self) -> std::sync::MutexGuard<'_, HashMap<String, LiveEntry>> {
        self.live
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// 关闭一条待回答问题所需的绑定信息。
pub(super) struct CloseQuestion<'a> {
    pub(super) session_id: &'a str,
    pub(super) run_id: &'a str,
    pub(super) turn_id: &'a str,
    pub(super) tool_call_id: &'a str,
    pub(super) question_id: &'a str,
    pub(super) status: QuestionStatus,
    pub(super) now_ms: u64,
    /// 无实时等待者时是否补齐问题工具调用的结果消息。
    pub(super) ensure_tool_result: bool,
}

pub(super) async fn close_pending(
    repositories: &Repositories,
    close: CloseQuestion<'_>,
) -> Result<bool, QuestionError> {
    crate::domain::repositories::with_unit_of_work(
        &*repositories.unit_of_work,
        async |repos| -> Result<bool, QuestionError> {
            if !repos
                .questions
                .mark_closed(close.question_id, close.status, close.now_ms)
                .await?
            {
                return Ok(false);
            }
            let payload = events::resolved_payload(
                close.run_id,
                close.turn_id,
                close.tool_call_id,
                close.question_id,
                close.status.as_str(),
                None,
                None,
            );
            repos
                .events
                .append_event(
                    close.session_id,
                    oc_protocol::EventKind::QuestionResolved,
                    payload,
                )
                .await?;
            if close.ensure_tool_result {
                append_expired_tool_result(repos, close.session_id, close.tool_call_id).await?;
            }
            Ok(true)
        },
    )
    .await
}

async fn append_expired_tool_result(
    repos: &Repositories,
    session_id: &str,
    tool_call_id: &str,
) -> Result<(), QuestionError> {
    let messages = repos.messages.list_messages(session_id).await?;
    let exists = messages.iter().any(|message| {
        message.role == MessageRole::Tool && message.tool_call_id.as_deref() == Some(tool_call_id)
    });
    if exists {
        return Ok(());
    }
    repos
        .messages
        .append_message(MessageDraft::tool(
            session_id,
            super::constants::EXPIRED_TOOL_RESULT,
            tool_call_id,
        ))
        .await?;
    Ok(())
}
