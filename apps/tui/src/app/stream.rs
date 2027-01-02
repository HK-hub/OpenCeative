//! 会话加载、事件流订阅与交互响应辅助。

use std::time::Duration;

use oc_client::{CoreClient, EventStream};
use oc_protocol::{ApprovalDecision, AskQuestionAnswer, config_keys};
use tokio::sync::{mpsc, watch};

use super::event::AppEvent;
use super::permission_mode::PermissionMode;
use crate::i18n::Text;

const EVENT_RETRY_DELAY: Duration = Duration::from_secs(1);
const APPROVAL_LIST_LIMIT: u32 = 200;

pub(super) async fn load_session(
    client: &CoreClient,
    session_id: &str,
    after_seq: u64,
    tx: &mpsc::UnboundedSender<AppEvent>,
    subscription: &watch::Sender<String>,
) {
    let session = match client.get_session(session_id).await {
        Ok(session) => session,
        Err(error) => {
            fail(tx, Text::CtxReadSession, error);
            return;
        }
    };
    let messages = client.list_messages(session_id).await.unwrap_or_default();
    let mut approvals = client.list_approvals(session_id).await.unwrap_or_default();
    approvals.retain(|approval| approval.decision.is_none());
    let questions = client.list_questions(session_id).await.unwrap_or_default();
    let summary = client.session_summary(session_id).await.ok();
    let last_seq = summary
        .as_ref()
        .map_or(after_seq, |summary| summary.last_event_seq.max(after_seq));
    let permission_mode = client
        .get_config(config_keys::PERMISSION_MODE, Some(session_id))
        .await
        .ok()
        .and_then(|resolved| resolved.value.as_str().map(str::to_owned))
        .unwrap_or_else(|| PermissionMode::Default.as_str().to_owned());
    let model = client
        .get_config(config_keys::HARNESS_DEFAULT_MODEL, Some(session_id))
        .await
        .ok()
        .and_then(|resolved| resolved.value.as_str().map(str::to_owned))
        .unwrap_or_default();
    let _ = tx.send(AppEvent::SessionLoaded {
        session: session.clone(),
        messages,
        approvals,
        questions,
        last_seq,
        summary: summary.map(Box::new),
    });
    let _ = tx.send(AppEvent::SessionConfigLoaded {
        permission_mode,
        model,
    });
    let _ = subscription.send(session_id.to_owned());
    let rx = subscription.subscribe();
    tokio::spawn(run_event_stream(
        client.clone(),
        session_id.to_owned(),
        last_seq,
        rx,
        tx.clone(),
    ));
}

async fn run_event_stream(
    client: CoreClient,
    session_id: String,
    after_seq: u64,
    mut subscription: watch::Receiver<String>,
    tx: mpsc::UnboundedSender<AppEvent>,
) {
    let mut stream = EventStream::new(client, session_id.clone(), after_seq);
    let mut was_error = false;
    loop {
        if *subscription.borrow() != session_id {
            break;
        }
        tokio::select! {
            changed = subscription.changed() => {
                if changed.is_err() || *subscription.borrow() != session_id {
                    break;
                }
            }
            result = stream.next() => match result {
                Ok(event) => {
                    if was_error {
                        was_error = false;
                        let _ = tx.send(AppEvent::EventStreamReconnected);
                    }
                    let _ = tx.send(AppEvent::ClientEvent(event));
                }
                Err(error) => {
                    was_error = true;
                    let _ = tx.send(AppEvent::EventStreamError(error.to_string()));
                    tokio::time::sleep(EVENT_RETRY_DELAY).await;
                }
            }
        }
    }
}

pub(super) async fn respond_approval(
    client: &CoreClient,
    session_id: &str,
    approval_id: &str,
    lease_epoch: u64,
    decision: ApprovalDecision,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    if let Err(error) = client
        .respond_approval(session_id, approval_id, lease_epoch, decision)
        .await
    {
        fail(tx, Text::CtxRespondApproval, error);
        return;
    }
    let mut approvals = client.list_approvals(session_id).await.unwrap_or_default();
    approvals.truncate(APPROVAL_LIST_LIMIT as usize);
    approvals.retain(|approval| approval.decision.is_none());
    let _ = tx.send(AppEvent::ApprovalsLoaded(approvals));
}

pub(super) async fn respond_question(
    client: &CoreClient,
    session_id: &str,
    question_id: &str,
    lease_epoch: u64,
    answers: Vec<AskQuestionAnswer>,
    supplement: Option<String>,
    tx: &mpsc::UnboundedSender<AppEvent>,
) {
    if let Err(error) = client
        .respond_question(session_id, question_id, lease_epoch, answers, supplement)
        .await
    {
        fail(tx, Text::CtxRespondQuestion, error);
        return;
    }
    let questions = client.list_questions(session_id).await.unwrap_or_default();
    let _ = tx.send(AppEvent::QuestionsLoaded(questions));
}

pub(super) fn fail(
    tx: &mpsc::UnboundedSender<AppEvent>,
    context: Text,
    error: impl std::fmt::Display,
) {
    let _ = tx.send(AppEvent::RpcFailed {
        context,
        message: error.to_string(),
    });
}
