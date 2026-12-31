//! 工具侧提问：持久化待回答问题组、写入事件并阻塞等待回答/取消/超时。

use std::future::Future;
use std::pin::Pin;
use std::time::Duration;

use oc_protocol::{AskUserQuestionResult, EventKind};
use tokio::sync::{oneshot, watch};

use crate::domain::repositories::with_unit_of_work;

use super::super::error::QuestionError;
use super::super::ports::QuestionGateway;
use super::super::types::{QuestionRecord, QuestionRequest, QuestionStatus};
use super::super::validation::validate_questions;
use super::live::LiveEntry;
use super::{QuestionBroker, events};

enum WaitOutcome {
    Answered(Result<AskUserQuestionResult, oneshot::error::RecvError>),
    Cancelled,
    Expired,
}

impl QuestionBroker {
    pub(super) async fn ask_inner(
        &self,
        request: QuestionRequest,
        cancel: &mut watch::Receiver<bool>,
    ) -> Result<AskUserQuestionResult, QuestionError> {
        validate_questions(&request.questions)?;
        if *cancel.borrow() {
            return Err(QuestionError::Cancelled);
        }
        let now_ms = self.clock.now_ms();
        let question_id = self.ids.new_id();
        let expires_at_ms = request
            .timeout_ms
            .map(|timeout_ms| now_ms.saturating_add(timeout_ms));
        let (reply_tx, reply_rx) = oneshot::channel();
        self.lock_live().insert(
            question_id.clone(),
            LiveEntry {
                session_id: request.session_id.clone(),
                run_id: request.run_id.clone(),
                turn_id: request.turn_id.clone(),
                tool_call_id: request.tool_call_id.clone(),
                controller_epoch: request.controller_epoch,
                questions: request.questions.clone(),
                expires_at_ms,
                reply: reply_tx,
            },
        );
        let record = QuestionRecord {
            id: question_id.clone(),
            session_id: request.session_id.clone(),
            run_id: request.run_id.clone(),
            turn_id: request.turn_id.clone(),
            tool_call_id: request.tool_call_id.clone(),
            controller_epoch: request.controller_epoch,
            questions: request.questions.clone(),
            status: QuestionStatus::Pending,
            created_at_ms: now_ms,
            expires_at_ms,
        };
        let requested = events::requested_payload(&question_id, &request, now_ms, expires_at_ms);
        let persisted = with_unit_of_work(
            &*self.repositories.unit_of_work,
            async |repos| -> Result<(), QuestionError> {
                repos.questions.create_pending(record).await?;
                repos
                    .events
                    .append_event(&request.session_id, EventKind::QuestionRequested, requested)
                    .await?;
                Ok(())
            },
        )
        .await;
        if let Err(error) = persisted {
            self.lock_live().remove(&question_id);
            return Err(error);
        }
        match wait_for_answer(reply_rx, cancel, request.timeout_ms).await {
            WaitOutcome::Answered(Ok(result)) => Ok(result),
            WaitOutcome::Answered(Err(_)) => Err(QuestionError::Closed),
            WaitOutcome::Cancelled => {
                self.abort_pending(&question_id, QuestionStatus::Cancelled)
                    .await;
                Err(QuestionError::Cancelled)
            }
            WaitOutcome::Expired => {
                self.abort_pending(&question_id, QuestionStatus::Expired)
                    .await;
                Err(QuestionError::Expired)
            }
        }
    }

    async fn abort_pending(&self, question_id: &str, status: QuestionStatus) {
        let Some(entry) = self.lock_live().remove(question_id) else {
            return;
        };
        let now_ms = self.clock.now_ms();
        if let Err(error) = super::close_pending(
            &self.repositories,
            super::CloseQuestion {
                session_id: &entry.session_id,
                run_id: &entry.run_id,
                turn_id: &entry.turn_id,
                tool_call_id: &entry.tool_call_id,
                question_id,
                status,
                now_ms,
                ensure_tool_result: false,
            },
        )
        .await
        {
            tracing::warn!(error = %error, "记录问题关闭状态失败");
        }
    }
}

async fn wait_for_answer(
    reply_rx: oneshot::Receiver<AskUserQuestionResult>,
    cancel: &mut watch::Receiver<bool>,
    timeout_ms: Option<u64>,
) -> WaitOutcome {
    match timeout_ms {
        Some(timeout_ms) => {
            let wait = tokio::time::sleep(Duration::from_millis(timeout_ms));
            tokio::pin!(wait);
            tokio::select! {
                result = reply_rx => WaitOutcome::Answered(result),
                _ = cancel.changed() => WaitOutcome::Cancelled,
                _ = &mut wait => WaitOutcome::Expired,
            }
        }
        None => {
            tokio::select! {
                result = reply_rx => WaitOutcome::Answered(result),
                _ = cancel.changed() => WaitOutcome::Cancelled,
            }
        }
    }
}

impl QuestionGateway for QuestionBroker {
    fn ask(
        &self,
        request: QuestionRequest,
        mut cancel: watch::Receiver<bool>,
    ) -> Pin<Box<dyn Future<Output = Result<AskUserQuestionResult, QuestionError>> + Send + '_>>
    {
        Box::pin(async move { self.ask_inner(request, &mut cancel).await })
    }
}
