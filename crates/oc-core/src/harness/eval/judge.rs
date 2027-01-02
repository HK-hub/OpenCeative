//! LLM-as-judge 端口实现：复用 `ChatProvider` 与结构化判定提示词。
//!
//! judge 只消费场景最终回复与 rubric，不读取工作区或事件，避免把实现细节
//! 泄漏给评分模型；返回严格 JSON，解析失败一律按失败处理（fail closed）。

use std::sync::Arc;

use serde::Deserialize;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ChatMessage, ChatProvider, ChatRequest};

use super::ports::{EvalFuture, EvalJudge, EvalJudgeRequest};
use super::trials::EvalJudgeVerdict;
use super::types::EvalError;

/// 判定提示词系统消息。
const JUDGE_SYSTEM_PROMPT: &str = "你是严格的评测裁判。只根据给定评分标准判断回答是否通过；\
输出必须是 JSON：{\"passed\": true|false, \"reason\": \"简短理由\"}。不要输出其他文本。";
/// judge 输出 token 上限。
const JUDGE_MAX_OUTPUT_TOKENS: u64 = 512;

/// 始终通过的 judge：用于未配置 rubric 或显式关闭评分的场景。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopEvalJudge;

impl EvalJudge for NoopEvalJudge {
    fn judge<'a>(
        &'a self,
        _request: EvalJudgeRequest<'a>,
        _cancel: CancelToken,
    ) -> EvalFuture<'a, Result<EvalJudgeVerdict, EvalError>> {
        Box::pin(async {
            Ok(EvalJudgeVerdict {
                passed: true,
                reason: None,
            })
        })
    }
}

/// 基于 `ChatProvider` 的 judge：每次判定发起一次独立模型请求。
pub struct ProviderEvalJudge {
    provider: Arc<dyn ChatProvider>,
    model: String,
}

impl ProviderEvalJudge {
    /// 使用指定 Provider 与模型构造 judge。
    pub fn new(provider: Arc<dyn ChatProvider>, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
        }
    }
}

impl EvalJudge for ProviderEvalJudge {
    fn judge<'a>(
        &'a self,
        request: EvalJudgeRequest<'a>,
        cancel: CancelToken,
    ) -> EvalFuture<'a, Result<EvalJudgeVerdict, EvalError>> {
        Box::pin(async move {
            let rubric = request.rubric.trim();
            let user = format!(
                "评分标准：\n{rubric}\n\n场景标识：{}\n\n待评回答：\n{}",
                request.scenario.id, request.final_response
            );
            let chat = ChatRequest {
                model: self.model.clone(),
                messages: vec![
                    ChatMessage::system(JUDGE_SYSTEM_PROMPT),
                    ChatMessage::user(user),
                ],
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: Some(JUDGE_MAX_OUTPUT_TOKENS),
                reasoning_effort: None,
            };
            let response = self
                .provider
                .complete(chat, cancel)
                .await
                .map_err(|error| EvalError::Judge(error.to_string()))?;
            let content = response.content.unwrap_or_default();
            parse_verdict(&content)
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawVerdict {
    passed: bool,
    #[serde(default)]
    reason: Option<String>,
}

/// 解析 judge JSON；允许模型用 ```json 代码块包裹，其他格式一律失败。
pub fn parse_verdict(content: &str) -> Result<EvalJudgeVerdict, EvalError> {
    let trimmed = content.trim();
    let json = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let raw: RawVerdict = serde_json::from_str(json)
        .map_err(|error| EvalError::Judge(format!("judge 输出不是合法 JSON：{error}")))?;
    Ok(EvalJudgeVerdict {
        passed: raw.passed,
        reason: raw.reason.filter(|reason| !reason.trim().is_empty()),
    })
}
