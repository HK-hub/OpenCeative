//! `ask_user_question` 工具：向用户发起结构化问题并阻塞等待结构化回答。

use std::sync::Arc;

use oc_protocol::{ApprovalRisk, AskQuestionItem, tools as tool_names};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::harness::question::{
    MAX_OPTIONS_PER_QUESTION, MAX_QUESTION_DESCRIPTION_CHARS, MAX_QUESTION_ID_CHARS,
    MAX_QUESTION_TITLE_CHARS, MAX_QUESTIONS, QuestionError, QuestionGateway, QuestionRequest,
};

use super::contract::{Tool, ToolCapabilities, ToolContext, ToolError, ToolFuture, ToolOutput};
use super::support::parse_arguments;

const TOOL_DESCRIPTION: &str = "向用户发起 1~12 个结构化选择题并等待回答。每个问题支持单选或\
多选、可标记推荐项，用户也可为每题填写自定义答案，并在全部问题后追加一段补充说明。\
适用于需求不明确、需要用户做关键取舍或确认高风险操作时；能直接查证的事实不要询问用户。";
const ERROR_CONTEXT_MISSING: &str = "ask_user_question 需要会话、run 与 turn 上下文";

#[derive(Debug, Deserialize)]
struct AskQuestionArgs {
    questions: Vec<AskQuestionItem>,
}

/// 用户提问工具；通过注入的 [`QuestionGateway`] 与 RPC 层共享待回答状态。
pub struct AskUserQuestionTool {
    gateway: Arc<dyn QuestionGateway>,
}

impl AskUserQuestionTool {
    /// 注入用户提问网关端口。
    pub fn new(gateway: Arc<dyn QuestionGateway>) -> Self {
        Self { gateway }
    }

    fn build_request(
        context: &ToolContext,
        questions: Vec<AskQuestionItem>,
    ) -> Result<QuestionRequest, ToolError> {
        let session_id = context
            .session_id
            .clone()
            .ok_or_else(|| ToolError::InvalidArguments(ERROR_CONTEXT_MISSING.to_owned()))?;
        let run_id = context
            .run_id
            .clone()
            .ok_or_else(|| ToolError::InvalidArguments(ERROR_CONTEXT_MISSING.to_owned()))?;
        let turn_id = context
            .turn_id
            .clone()
            .ok_or_else(|| ToolError::InvalidArguments(ERROR_CONTEXT_MISSING.to_owned()))?;
        let tool_call_id = context
            .tool_call_id
            .clone()
            .ok_or_else(|| ToolError::InvalidArguments(ERROR_CONTEXT_MISSING.to_owned()))?;
        Ok(QuestionRequest {
            session_id,
            run_id,
            turn_id,
            tool_call_id,
            controller_epoch: context.controller_epoch,
            timeout_ms: context.settings.question.timeout_ms,
            questions,
        })
    }
}

impl Tool for AskUserQuestionTool {
    fn name(&self) -> &str {
        tool_names::ASK_USER_QUESTION
    }

    fn description(&self) -> &str {
        TOOL_DESCRIPTION
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "questions": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_QUESTIONS,
                    "items": {
                        "type": "object",
                        "properties": {
                            "id": {"type": "string", "minLength": 1, "maxLength": MAX_QUESTION_ID_CHARS},
                            "title": {"type": "string", "minLength": 1, "maxLength": MAX_QUESTION_TITLE_CHARS},
                            "description": {"type": "string", "maxLength": MAX_QUESTION_DESCRIPTION_CHARS},
                            "selection_mode": {"type": "string", "enum": ["single", "multiple"]},
                            "option_items": {
                                "type": "array",
                                "maxItems": MAX_OPTIONS_PER_QUESTION,
                                "items": {
                                    "type": "object",
                                    "properties": {
                                        "id": {"type": "string", "minLength": 1},
                                        "title": {"type": "string", "minLength": 1},
                                        "content": {"type": "string"},
                                        "recommended": {"type": "boolean"}
                                    },
                                    "required": ["id", "title"],
                                    "additionalProperties": false
                                }
                            }
                        },
                        "required": ["id", "title", "selection_mode", "option_items"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["questions"],
            "additionalProperties": false
        })
    }

    fn risk(&self) -> ApprovalRisk {
        ApprovalRisk::Low
    }

    fn capabilities(&self) -> ToolCapabilities {
        // 交互提问必须串行，避免同一 turn 内并发弹出多个问题组造成回答错配。
        ToolCapabilities::default()
    }

    fn execute<'a>(
        &'a self,
        context: &'a ToolContext,
        arguments: Value,
    ) -> ToolFuture<'a, Result<ToolOutput, ToolError>> {
        Box::pin(async move {
            if !context.settings.question.enabled {
                return Err(ToolError::Question(QuestionError::Disabled.to_string()));
            }
            let args: AskQuestionArgs = parse_arguments(arguments)?;
            let request = Self::build_request(context, args.questions)?;
            match self.gateway.ask(request, context.cancel.clone()).await {
                Ok(result) => {
                    let content = serde_json::to_string_pretty(&result)
                        .map_err(|error| ToolError::Question(error.to_string()))?;
                    Ok(ToolOutput::success(content))
                }
                Err(QuestionError::Cancelled) => Err(ToolError::Cancelled),
                Err(
                    error @ (QuestionError::InvalidQuestions(_) | QuestionError::InvalidAnswers(_)),
                ) => Err(ToolError::InvalidArguments(error.to_string())),
                Err(error) => Err(ToolError::Question(error.to_string())),
            }
        })
    }
}
