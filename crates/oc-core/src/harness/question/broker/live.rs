//! 进程内实时等待条目：保存 oneshot 与绑定校验所需快照。

use oc_protocol::{AskQuestionItem, AskUserQuestionResult};
use tokio::sync::oneshot;

pub(super) struct LiveEntry {
    pub(super) session_id: String,
    pub(super) run_id: String,
    pub(super) turn_id: String,
    pub(super) tool_call_id: String,
    pub(super) controller_epoch: Option<u64>,
    pub(super) questions: Vec<AskQuestionItem>,
    pub(super) expires_at_ms: Option<u64>,
    pub(super) reply: oneshot::Sender<AskUserQuestionResult>,
}

impl LiveEntry {
    pub(super) fn snapshot(&self) -> LiveSnapshot {
        LiveSnapshot {
            session_id: self.session_id.clone(),
            controller_epoch: self.controller_epoch,
            questions: self.questions.clone(),
            expires_at_ms: self.expires_at_ms,
        }
    }
}

/// 实时等待条目的只读快照，避免校验期间持有互斥锁。
#[derive(Clone)]
pub(super) struct LiveSnapshot {
    pub(super) session_id: String,
    pub(super) controller_epoch: Option<u64>,
    pub(super) questions: Vec<AskQuestionItem>,
    pub(super) expires_at_ms: Option<u64>,
}

impl LiveSnapshot {
    pub(super) fn matches(&self, session_id: &str, lease_epoch: u64, now_ms: u64) -> bool {
        self.session_id == session_id
            && self
                .controller_epoch
                .is_none_or(|expected| expected == lease_epoch)
            && self.expires_at_ms.is_none_or(|expires| expires > now_ms)
    }
}
