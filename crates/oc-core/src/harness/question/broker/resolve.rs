//! 回答提交：实时唤醒等待工具；跨重启恢复时补齐 tool result 并标记需要续跑。

use std::collections::HashSet;

use oc_protocol::{AskQuestionAnswer, AskUserQuestionResult, EventKind, MessageNode, MessageRole};

use crate::domain::models::MessageDraft;
use crate::domain::repositories::{
    QuestionTransition, Repositories, WakeSource, with_unit_of_work,
};

use super::super::error::QuestionError;
use super::super::types::{QuestionRecord, QuestionResolveOutcome, QuestionStatus};
use super::super::validation::validate_answers;
use super::QuestionBroker;
use super::events;
use super::live::LiveSnapshot;

const INTERRUPTED_TOOL_RESULT: &str =
    "[harness] 工具调用因进程中断未完成，未产生结果；请根据当前上下文继续。";

struct ResolveInput<'a> {
    session_id: &'a str,
    question_id: &'a str,
    lease_epoch: u64,
    answers: &'a [AskQuestionAnswer],
    supplement: Option<&'a str>,
    now_ms: u64,
}

impl QuestionBroker {
    /// 校验并解决一条待回答问题组。
    ///
    /// - 内存中存在实时等待者：写入数据库与事件后唤醒该工具；
    /// - 仅存在持久化记录（进程重启恢复）：写入数据库与事件、补齐工具结果消息，
    ///   返回 [`QuestionResolveOutcome::ResolvedRecovered`] 由调用方唤醒会话续跑；
    /// - 答案非法返回 [`QuestionError::InvalidAnswers`] 且保留待回答状态。
    pub async fn resolve(
        &self,
        session_id: &str,
        question_id: &str,
        lease_epoch: u64,
        answers: &[AskQuestionAnswer],
        supplement: Option<&str>,
    ) -> Result<QuestionResolveOutcome, QuestionError> {
        let input = ResolveInput {
            session_id,
            question_id,
            lease_epoch,
            answers,
            supplement,
            now_ms: self.clock.now_ms(),
        };
        if let Some(snapshot) = self.live_snapshot(question_id) {
            return self.resolve_live(&input, snapshot).await;
        }
        self.resolve_recovered(&input).await
    }

    pub(super) fn live_snapshot(&self, question_id: &str) -> Option<LiveSnapshot> {
        self.lock_live()
            .get(question_id)
            .map(|entry| entry.snapshot())
    }

    async fn resolve_live(
        &self,
        input: &ResolveInput<'_>,
        snapshot: LiveSnapshot,
    ) -> Result<QuestionResolveOutcome, QuestionError> {
        if !snapshot.matches(input.session_id, input.lease_epoch, input.now_ms) {
            return Ok(QuestionResolveOutcome::NotResolved);
        }
        let (normalized, normalized_supplement) =
            validate_answers(&snapshot.questions, input.answers, input.supplement)?;
        let Some(entry) = self.lock_live().remove(input.question_id) else {
            return Ok(QuestionResolveOutcome::NotResolved);
        };
        let answers_json = serde_json::to_string(&normalized)?;
        let result = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<QuestionResolveOutcome, QuestionError> {
                let transition = repos
                    .questions
                    .mark_resolved(
                        input.question_id,
                        &answers_json,
                        normalized_supplement.as_deref(),
                        input.now_ms,
                    )
                    .await?;
                if transition != QuestionTransition::Resolved {
                    return Ok(QuestionResolveOutcome::NotResolved);
                }
                let payload = events::resolved_payload(
                    &entry.run_id,
                    &entry.turn_id,
                    &entry.tool_call_id,
                    input.question_id,
                    QuestionStatus::Resolved.as_str(),
                    Some(&normalized),
                    normalized_supplement.as_deref(),
                );
                repos
                    .events
                    .append_event(input.session_id, EventKind::QuestionResolved, payload)
                    .await?;
                Ok(QuestionResolveOutcome::ResolvedLive)
            },
        )
        .await;
        match result {
            Ok(outcome) => {
                if outcome.is_resolved() {
                    let _ = entry.reply.send(AskUserQuestionResult {
                        answers: normalized,
                        supplement: normalized_supplement,
                    });
                }
                Ok(outcome)
            }
            Err(error) => {
                self.lock_live().insert(input.question_id.to_owned(), entry);
                Err(error)
            }
        }
    }

    async fn resolve_recovered(
        &self,
        input: &ResolveInput<'_>,
    ) -> Result<QuestionResolveOutcome, QuestionError> {
        let Some(record) = self
            .repositories
            .questions
            .get_pending(input.question_id)
            .await?
        else {
            return Ok(QuestionResolveOutcome::NotResolved);
        };
        if !record_belongs_to(&record, input.session_id, input.lease_epoch) {
            return Ok(QuestionResolveOutcome::NotResolved);
        }
        if record
            .expires_at_ms
            .is_some_and(|expires| expires <= input.now_ms)
        {
            if let Err(error) = self
                .close_record(&record, QuestionStatus::Expired, input.now_ms, true)
                .await
            {
                tracing::warn!(error = %error, question_id = %record.id, "关闭过期问题失败");
            }
            return Ok(QuestionResolveOutcome::NotResolved);
        }
        let (normalized, normalized_supplement) =
            validate_answers(&record.questions, input.answers, input.supplement)?;
        let answers_json = serde_json::to_string(&normalized)?;
        let tool_output = serde_json::to_string_pretty(&AskUserQuestionResult {
            answers: normalized.clone(),
            supplement: normalized_supplement.clone(),
        })?;
        with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<QuestionResolveOutcome, QuestionError> {
                let transition = repos
                    .questions
                    .mark_resolved(
                        input.question_id,
                        &answers_json,
                        normalized_supplement.as_deref(),
                        input.now_ms,
                    )
                    .await?;
                if transition != QuestionTransition::Resolved {
                    return Ok(QuestionResolveOutcome::NotResolved);
                }
                let payload = events::resolved_payload(
                    &record.run_id,
                    &record.turn_id,
                    &record.tool_call_id,
                    input.question_id,
                    QuestionStatus::Resolved.as_str(),
                    Some(&normalized),
                    normalized_supplement.as_deref(),
                );
                repos
                    .events
                    .append_event(&record.session_id, EventKind::QuestionResolved, payload)
                    .await?;
                append_tool_results(repos, &record, &tool_output).await?;
                repos
                    .session_runner
                    .mark_wake(&record.session_id, WakeSource::QuestionResume, input.now_ms)
                    .await?;
                Ok(QuestionResolveOutcome::ResolvedRecovered {
                    session_id: record.session_id.clone(),
                })
            },
        )
        .await
    }
}

async fn append_tool_results(
    repos: &Repositories,
    record: &QuestionRecord,
    output: &str,
) -> Result<(), QuestionError> {
    let messages = repos.messages.list_messages(&record.session_id).await?;
    for tool_call_id in recoverable_tool_result_ids(&messages, &record.tool_call_id) {
        let content = if tool_call_id == record.tool_call_id {
            output.to_owned()
        } else {
            INTERRUPTED_TOOL_RESULT.to_owned()
        };
        repos
            .messages
            .append_message(MessageDraft::tool(
                &record.session_id,
                content,
                tool_call_id,
            ))
            .await?;
    }
    Ok(())
}

fn record_belongs_to(record: &QuestionRecord, session_id: &str, lease_epoch: u64) -> bool {
    record.session_id == session_id
        && record
            .controller_epoch
            .is_none_or(|expected| expected == lease_epoch)
}

/// 计算需要补齐的 tool result 调用标识（按 assistant 消息中 tool_calls 顺序）。
fn recoverable_tool_result_ids(
    messages: &[MessageNode],
    question_tool_call_id: &str,
) -> Vec<String> {
    let Some(index) = messages.iter().rposition(|message| {
        message.role == MessageRole::Assistant
            && message
                .tool_calls
                .iter()
                .any(|call| call.id == question_tool_call_id)
    }) else {
        return vec![question_tool_call_id.to_owned()];
    };
    let existing: HashSet<&str> = messages[index + 1..]
        .iter()
        .filter(|message| message.role == MessageRole::Tool)
        .filter_map(|message| message.tool_call_id.as_deref())
        .collect();
    let mut ids: Vec<String> = messages[index]
        .tool_calls
        .iter()
        .map(|call| call.id.clone())
        .filter(|id| !existing.contains(id.as_str()))
        .collect();
    if !ids.iter().any(|id| id == question_tool_call_id) {
        ids.push(question_tool_call_id.to_owned());
    }
    ids
}
