//! 审批阶段：创建审批记录/事件、等待决定并处理拒绝、取消与过期。

use oc_protocol::ApprovalDecision;

use crate::domain::models::ApprovalRecord;
use crate::harness::approval::{ApprovalError, ApprovalPrompt, ApprovalScope};
use crate::harness::error::HarnessError;
use crate::harness::execution::CancelToken;
use crate::harness::hooks::{HookContext, HookOutcome, HookScope, PermissionPayload};
use crate::harness::policy::{ApprovalRuleWriteRequest, PolicyAction, risk_label};
use crate::harness::tools::ToolOutput;

use super::constants::{
    APPROVAL_DECISION_EXPIRED, APPROVAL_EXPIRED_MESSAGE, APPROVAL_SUMMARY_LIMIT, REJECTED_BY_USER,
    STATUS_HOOK_BLOCKED, STATUS_REJECTED,
};
use super::digest::{arguments_digest, truncate_chars};
use super::events::{approval_decision_label, record_approval_requested, record_approval_resolved};
use super::executor::DefaultToolExecutor;
use super::prepare::{CallStage, PreparedCall};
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
    pub(super) approval_session_id: String,
    pub(super) origin_session_id: Option<String>,
    pub(super) origin_label: Option<String>,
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
        if prepared.hook_allow {
            return Ok(ApprovalStage::Authorized(None));
        }
        let scope = self.deps.approvals.approval_scope(&request.session_id);
        let draft = self.build_approval_draft(request, prepared, scope.as_ref());
        let hook_outcome = self.permission_hook(request, prepared, &draft).await;
        if let Some(reason) = hook_outcome.block_reason() {
            super::hook_events::permission_denied(
                &self.deps.hooks,
                request,
                prepared.tool.name(),
                &prepared.arguments,
                prepared.tool.risk(),
                &format!("审批 Hook 阻断：{reason}"),
            )
            .await;
            let CallStage::Finished(record) = self
                .reject_before_policy(
                    request,
                    STATUS_HOOK_BLOCKED,
                    format!("审批被 Hook 阻断：{reason}"),
                    "Hook 阻断审批请求",
                )
                .await?
            else {
                return Err(HarnessError::Internal(
                    "Hook 阻断审批未生成拒绝记录".to_owned(),
                ));
            };
            return Ok(ApprovalStage::Finished(record));
        }
        if hook_outcome.is_allowed() {
            return Ok(ApprovalStage::Authorized(None));
        }
        let pending = self.open_approval(request, prepared, draft).await?;
        let approval_session_id = pending.prompt.session_id.clone();
        match self
            .deps
            .approvals
            .request_approval(pending.prompt, cancel)
            .await
        {
            Ok(decision) => {
                self.finish_approval(
                    request,
                    prepared,
                    &pending.id,
                    &approval_session_id,
                    decision,
                )
                .await
            }
            Err(ApprovalError::Cancelled) => Err(HarnessError::Cancelled),
            Err(ApprovalError::Expired) => {
                self.expire_approval(request, prepared, &pending.id, &approval_session_id)
                    .await
            }
            Err(error) => Err(HarnessError::Approval(error)),
        }
    }

    async fn finish_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        approval_id: &str,
        approval_session_id: &str,
        decision: ApprovalDecision,
    ) -> Result<ApprovalStage, HarnessError> {
        let label = approval_decision_label(decision);
        record_approval_resolved(&self.deps, request, approval_session_id, approval_id, label)
            .await?;
        if decision == ApprovalDecision::Deny {
            return self
                .reject_after_approval(request, prepared, approval_id.to_owned(), REJECTED_BY_USER)
                .await;
        }
        if matches!(
            decision,
            ApprovalDecision::AllowSession | ApprovalDecision::AllowAlways
        ) {
            let request_rule = ApprovalRuleWriteRequest {
                session_id: request.session_id.clone(),
                effective_scope: request.effective_scope.clone(),
                tool_name: request.call.name.clone(),
                permanent: decision == ApprovalDecision::AllowAlways,
            };
            if let Err(error) = self
                .deps
                .permission_rules
                .append_approval_rule(request_rule)
                .await
            {
                tracing::warn!(error = %error, "审批记忆规则写入失败，本次允许仍生效");
            }
        }
        Ok(ApprovalStage::Authorized(Some(approval_id.to_owned())))
    }

    async fn expire_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        approval_id: &str,
        approval_session_id: &str,
    ) -> Result<ApprovalStage, HarnessError> {
        record_approval_resolved(
            &self.deps,
            request,
            approval_session_id,
            approval_id,
            APPROVAL_DECISION_EXPIRED,
        )
        .await?;
        self.reject_after_approval(
            request,
            prepared,
            approval_id.to_owned(),
            APPROVAL_EXPIRED_MESSAGE,
        )
        .await
    }

    async fn open_approval(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        draft: ApprovalDraft,
    ) -> Result<PendingApproval, HarnessError> {
        self.persist_pending(request, prepared, &draft).await?;
        record_approval_requested(&self.deps, request, &draft).await?;
        let prompt = ApprovalPrompt {
            id: draft.id.clone(),
            session_id: draft.approval_session_id.clone(),
            run_id: request.run_id.clone(),
            tool_call_id: request.call.id.clone(),
            tool_name: request.call.name.clone(),
            risk: draft.risk,
            summary: draft.summary.clone(),
            call_index: request.call_index,
            arguments_digest: draft.digest.clone(),
            controller_epoch: request.controller_epoch,
            expires_at_ms: draft.expires_at_ms,
        };
        Ok(PendingApproval {
            id: draft.id,
            prompt,
        })
    }

    async fn permission_hook(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        draft: &ApprovalDraft,
    ) -> HookOutcome {
        let scope = HookScope::with_cwd(
            &request.session_id,
            &request.run_id,
            &request.turn_id,
            &request.cwd,
        );
        let scope = match &request.current_model_policy {
            Some(policy) => scope.with_model(policy.model.clone()),
            None => scope,
        };
        let payload = PermissionPayload {
            tool_name: prepared.tool.name().to_owned(),
            tool_input: prepared.arguments.clone(),
            tool_use_id: Some(request.call.id.clone()),
            risk: risk_label(draft.risk).to_owned(),
            summary: draft.summary.clone(),
            decision: None,
            reason: None,
        };
        self.deps
            .hooks
            .evaluate_async(&HookContext::permission_request(scope, payload))
            .await
    }

    fn build_approval_draft(
        &self,
        request: &ToolExecutionRequest,
        prepared: &PreparedCall,
        scope: Option<&ApprovalScope>,
    ) -> ApprovalDraft {
        let id = self.deps.ids.new_id();
        let arguments_json = serde_json::to_string(&prepared.arguments)
            .unwrap_or_else(|_| request.call.arguments.clone());
        let digest = arguments_digest(&arguments_json);
        let ttl_ms = prepared
            .decision
            .obligations
            .approval_ttl_ms
            .unwrap_or_else(|| request.settings.permission.approval_ttl_ms.max(1));
        let now_ms = self.deps.clock.now_ms();
        let risk = prepared.tool.risk();
        let (approval_session_id, origin_session_id, origin_label) = scope
            .filter(|scope| scope.session_id != request.session_id)
            .map_or_else(
                || (request.session_id.clone(), None, None),
                |scope| {
                    (
                        scope.session_id.clone(),
                        Some(request.session_id.clone()),
                        scope.origin_label.clone(),
                    )
                },
            );
        let summary = approval_summary(
            prepared.tool.name(),
            risk,
            &arguments_json,
            origin_label.as_deref(),
        );
        ApprovalDraft {
            id,
            approval_session_id,
            origin_session_id,
            origin_label,
            digest,
            summary,
            risk,
            now_ms,
            expires_at_ms: Some(now_ms.saturating_add(ttl_ms)),
        }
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
                session_id: draft.approval_session_id.clone(),
                origin_session_id: draft.origin_session_id.clone(),
                origin_label: draft.origin_label.clone(),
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
        prepared: &PreparedCall,
        approval_id: String,
        message: &str,
    ) -> Result<ApprovalStage, HarnessError> {
        super::hook_events::permission_denied(
            &self.deps.hooks,
            request,
            prepared.tool.name(),
            &prepared.arguments,
            prepared.tool.risk(),
            message,
        )
        .await;
        Ok(ApprovalStage::Finished(ToolExecutionRecord {
            output: ToolOutput {
                content: message.to_owned(),
                is_error: true,
            },
            policy: prepared.decision.clone(),
            approval_id: Some(approval_id),
            status: STATUS_REJECTED.to_owned(),
            hook_context: prepared.hook_context.clone(),
        }))
    }
}

fn approval_summary(
    tool_name: &str,
    risk: oc_protocol::ApprovalRisk,
    arguments: &str,
    origin_label: Option<&str>,
) -> String {
    let arguments = truncate_chars(arguments, APPROVAL_SUMMARY_LIMIT);
    match origin_label {
        Some(label) => format!(
            "队友 {} 的工具 {tool_name} 请求执行（风险 {}），参数：{arguments}",
            truncate_chars(label, APPROVAL_SUMMARY_LIMIT),
            risk_label(risk),
        ),
        None => format!(
            "工具 {tool_name} 请求执行（风险 {}），参数：{arguments}",
            risk_label(risk),
        ),
    }
}
