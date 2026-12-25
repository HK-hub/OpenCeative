//! 审批阶段：创建审批记录/事件、等待决定并处理拒绝、取消与过期。

use oc_protocol::ApprovalDecision;

use crate::domain::models::ApprovalRecord;
use crate::harness::approval::{ApprovalError, ApprovalPrompt, DEFAULT_APPROVAL_TTL_MS};
use crate::harness::error::HarnessError;
use crate::harness::execution::CancelToken;
use crate::harness::policy::{PolicyAction, PolicyDecision, risk_label};
use crate::harness::tools::ToolOutput;

use super::constants::{
    APPROVAL_DECISION_EXPIRED, APPROVAL_EXPIRED_MESSAGE, APPROVAL_SUMMARY_LIMIT, REJECTED_BY_USER,
    STATUS_REJECTED,
};
use super::digest::{arguments_digest, truncate_chars};
use super::events::{
    approval_decision_label, record_approval_requested, record_approval_resolved, record_completed,
};
use super::executor::DefaultToolExecutor;
use super::prepare::PreparedCall;
use super::types::{ToolExecutionRecord, ToolExecutionRequest};

/// 审批阶段结果：已授权（可选审批 ID）或用户拒绝/过期。
pub(super) enum ApprovalStage {
    Authorized(Option<String>),
    Finished(ToolExecutionRecord),
}

struct PendingApproval {
    id: String,
    prompt: ApprovalPrompt,
}

/// 待持久化与事件化的审批草案；集中承载审批创建阶段产生的不变量。
pub(super) struct ApprovalDraft {
    pub(super) id: String,
    pub(super) digest: String,
    pub(super) summary: String,
    pub(super) risk: oc_protocol::ApprovalRisk,
    pub(super) now_ms: u64,
    pub(super) expires_at_ms: Option<u64>,
}

impl DefaultToolExecutor {
    pub(super) async fn approve_call(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        cancel: CancelToken,
    ) -> Result<ApprovalStage, HarnessError> {
        if prepared.decision.action != PolicyAction::Ask {
            return Ok(ApprovalStage::Authorized(None));
        }
        let pending = self.open_approval(request, prepared).await?;
        match self
            .deps
            .approvals
            .request_approval(pending.prompt, cancel)
            .await
        {
            Ok(decision) => {
                self.finish_approval(request, prepared, pending.id, decision)
                    .await
            }
            Err(ApprovalError::Cancelled) => Err(HarnessError::Cancelled),
            Err(ApprovalError::Expired) => {
                self.expire_approval(request, prepared, pending.id).await
            }
            Err(error) => Err(HarnessError::Approval(error)),
        }
    }

    async fn finish_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        approval_id: String,
        decision: ApprovalDecision,
    ) -> Result<ApprovalStage, HarnessError> {
        let label = approval_decision_label(decision);
        record_approval_resolved(&self.deps, request, &approval_id, label).await?;
        if decision == ApprovalDecision::Deny {
            return self
                .reject_after_approval(request, &prepared.decision, approval_id, REJECTED_BY_USER)
                .await;
        }
        Ok(ApprovalStage::Authorized(Some(approval_id)))
    }

    async fn expire_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        approval_id: String,
    ) -> Result<ApprovalStage, HarnessError> {
        record_approval_resolved(&self.deps, request, &approval_id, APPROVAL_DECISION_EXPIRED)
            .await?;
        self.reject_after_approval(
            request,
            &prepared.decision,
            approval_id,
            APPROVAL_EXPIRED_MESSAGE,
        )
        .await
    }

    async fn open_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
    ) -> Result<PendingApproval, HarnessError> {
        let id = self.deps.ids.new_id();
        let digest = arguments_digest(&request.call.arguments);
        let ttl_ms = prepared
            .decision
            .obligations
            .approval_ttl_ms
            .unwrap_or(DEFAULT_APPROVAL_TTL_MS);
        let now_ms = self.deps.clock.now_ms();
        let expires_at_ms = Some(now_ms.saturating_add(ttl_ms));
        let risk = prepared.tool.risk();
        let draft = ApprovalDraft {
            id,
            digest,
            summary: format!(
                "工具 {} 请求执行（风险 {}），参数：{}",
                prepared.tool.name(),
                risk_label(risk),
                truncate_chars(&request.call.arguments, APPROVAL_SUMMARY_LIMIT)
            ),
            risk,
            now_ms,
            expires_at_ms,
        };
        self.persist_pending(request, prepared, &draft).await?;
        record_approval_requested(&self.deps, request, &draft).await?;
        let prompt = ApprovalPrompt {
            id: draft.id.clone(),
            session_id: request.session_id.clone(),
            run_id: request.run_id.clone(),
            tool_call_id: request.call.id.clone(),
            tool_name: request.call.name.clone(),
            risk: draft.risk,
            summary: draft.summary,
            call_index: request.call_index,
            arguments_digest: draft.digest,
            controller_epoch: request.controller_epoch,
            expires_at_ms: draft.expires_at_ms,
        };
        Ok(PendingApproval {
            id: draft.id,
            prompt,
        })
    }

    async fn persist_pending(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        draft: &ApprovalDraft,
    ) -> Result<(), HarnessError> {
        let Some(store) = &self.deps.approval_store else {
            return Ok(());
        };
        store
            .create_pending(ApprovalRecord {
                id: draft.id.clone(),
                session_id: request.session_id.clone(),
                run_id: Some(request.run_id.clone()),
                turn_id: Some(request.turn_id.clone()),
                tool_call_id: request.call.id.clone(),
                tool_name: Some(prepared.tool.name().to_owned()),
                call_index: Some(request.call_index),
                arguments_digest: Some(draft.digest.clone()),
                risk: risk_label(draft.risk).to_owned(),
                summary: draft.summary.clone(),
                expires_at_ms: draft.expires_at_ms,
                decision: None,
                created_at_ms: draft.now_ms,
            })
            .await?;
        Ok(())
    }

    async fn reject_after_approval(
        &self,
        request: &ToolExecutionRequest,
        decision: &PolicyDecision,
        approval_id: String,
        message: &str,
    ) -> Result<ApprovalStage, HarnessError> {
        record_completed(&self.deps, request, STATUS_REJECTED).await?;
        Ok(ApprovalStage::Finished(ToolExecutionRecord {
            output: ToolOutput {
                content: message.to_owned(),
                is_error: true,
            },
            policy: decision.clone(),
            approval_id: Some(approval_id),
            status: STATUS_REJECTED.to_owned(),
        }))
    }
}
