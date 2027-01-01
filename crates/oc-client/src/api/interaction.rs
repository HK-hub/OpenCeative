//! Turn 提交/取消、工具审批与用户提问的类型化方法。

use oc_protocol::{
    ApprovalDecision, ApprovalListParams, ApprovalListResult, ApprovalRequest,
    ApprovalRespondParams, ApprovalRespondResult, AskQuestionAnswer, MessageAttachment,
    PendingQuestion, QuestionListParams, QuestionListResult, QuestionRespondParams,
    QuestionRespondResult, TurnCancelParams, TurnCancelResult, TurnStartParams, TurnSubmitResult,
    methods,
};

use crate::client::CoreClient;
use crate::error::ClientError;

impl CoreClient {
    /// 提交一轮异步 turn（返回后通过事件流观察进度与结果）。
    pub async fn submit_turn(
        &self,
        session_id: &str,
        lease_epoch: u64,
        prompt: String,
        attachments: Vec<MessageAttachment>,
    ) -> Result<TurnSubmitResult, ClientError> {
        self.call(
            methods::TURN_SUBMIT,
            &TurnStartParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                prompt,
                attachments,
            },
        )
        .await
    }

    /// 取消会话当前活动的 turn。
    pub async fn cancel_turn(
        &self,
        session_id: &str,
        lease_epoch: u64,
    ) -> Result<TurnCancelResult, ClientError> {
        self.call(
            methods::TURN_CANCEL,
            &TurnCancelParams {
                session_id: session_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
            },
        )
        .await
    }

    /// 列出会话待审批与近期审批请求。
    pub async fn list_approvals(
        &self,
        session_id: &str,
    ) -> Result<Vec<ApprovalRequest>, ClientError> {
        let result: ApprovalListResult = self
            .call(
                methods::APPROVAL_LIST,
                &ApprovalListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.approvals)
    }

    /// 回答一条审批请求。
    pub async fn respond_approval(
        &self,
        session_id: &str,
        approval_id: &str,
        lease_epoch: u64,
        decision: ApprovalDecision,
    ) -> Result<ApprovalRespondResult, ClientError> {
        self.call(
            methods::APPROVAL_RESPOND,
            &ApprovalRespondParams {
                session_id: session_id.to_owned(),
                approval_id: approval_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                decision,
            },
        )
        .await
    }

    /// 列出会话待回答的问题组。
    pub async fn list_questions(
        &self,
        session_id: &str,
    ) -> Result<Vec<PendingQuestion>, ClientError> {
        let result: QuestionListResult = self
            .call(
                methods::QUESTION_LIST,
                &QuestionListParams {
                    session_id: session_id.to_owned(),
                },
            )
            .await?;
        Ok(result.questions)
    }

    /// 回答一组问题（可附带最终补充回答）。
    pub async fn respond_question(
        &self,
        session_id: &str,
        question_id: &str,
        lease_epoch: u64,
        answers: Vec<AskQuestionAnswer>,
        supplement: Option<String>,
    ) -> Result<QuestionRespondResult, ClientError> {
        self.call(
            methods::QUESTION_RESPOND,
            &QuestionRespondParams {
                session_id: session_id.to_owned(),
                question_id: question_id.to_owned(),
                client_id: self.client_id().to_owned(),
                lease_epoch,
                answers,
                supplement,
            },
        )
        .await
    }
}
