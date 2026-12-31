//! Turn 准备阶段：会话加载、作用域设置解析、校验与工作目录解析。

use std::path::PathBuf;
use std::sync::Arc;

use oc_protocol::{MessageAttachment, Session};

use crate::domain::error::StoreError;
use crate::harness::error::HarnessError;
use crate::harness::model_policy::ModelExecutionPolicy;
use crate::harness::settings::HarnessSettings;

use super::super::turn_lifecycle::{TurnInvocation, resolve_effective_cwd};
use super::super::types::TurnIdentifiers;
use super::{TurnPipeline, validate_attachments};

/// 准备阶段解析完成的不可变/待消费输入。
pub(super) struct PreparedTurn {
    pub(super) session: Session,
    pub(super) settings: Arc<HarnessSettings>,
    pub(super) allowed_tools: Option<Vec<String>>,
    pub(super) cwd: PathBuf,
    pub(super) model_policy: Option<ModelExecutionPolicy>,
    pub(super) pending_prompt: Option<String>,
    pub(super) pending_attachments: Vec<MessageAttachment>,
    pub(super) pending_identifiers: Option<TurnIdentifiers>,
    pub(super) pending_from_inbox: bool,
    pub(super) pending_resolve_input: bool,
}

impl TurnPipeline<'_> {
    pub(super) async fn prepare(
        &self,
        session_id: &str,
        invocation: TurnInvocation,
    ) -> Result<PreparedTurn, HarnessError> {
        validate_attachments(&invocation.attachments)?;
        let session = self
            .agent
            .sessions
            .get_session(session_id)
            .await?
            .ok_or_else(|| StoreError::SessionNotFound(session_id.to_owned()))?;
        let resolved = self
            .agent
            .scope_resolver
            .resolve(&session, self.agent.settings.snapshot())
            .await?;
        let settings = resolved.settings;
        settings.validate()?;
        let cwd = resolve_effective_cwd(&session.cwd, invocation.cwd_override)?;
        Ok(PreparedTurn {
            session,
            settings,
            allowed_tools: resolved.allowed_tools,
            cwd,
            model_policy: invocation.model_policy,
            pending_prompt: invocation.prompt,
            pending_attachments: invocation.attachments,
            pending_identifiers: invocation.identifiers,
            pending_from_inbox: invocation.from_inbox,
            pending_resolve_input: invocation.resolve_input,
        })
    }
}
