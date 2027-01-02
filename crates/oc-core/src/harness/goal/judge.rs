//! 目标完成独立判定：复用 `ChatProvider` 对模型报告的 complete 做二次校验。
//!
//! judge 只读取 objective 与模型给出的完成理由，不信任模型自述；输出必须是
//! 严格 JSON，解析失败按拒绝处理（fail closed）。

use std::sync::Arc;

use serde::Deserialize;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ChatMessage, ChatProvider, ChatRequest};

use super::error::GoalError;
use super::ports::{GoalFuture, GoalJudge, GoalJudgeContext, GoalJudgeVerdict};

/// judge 系统提示词。
const JUDGE_SYSTEM_PROMPT: &str = "你是严格的目标完成裁判。只根据目标与完成理由判断目标是否真正达成；\
不确定时返回 false。输出必须是 JSON：{\"passed\": true|false, \"reason\": \"简短理由\"}。";
/// judge 输出 token 上限。
const JUDGE_MAX_OUTPUT_TOKENS: u64 = 256;

/// 始终认可的 judge：用于未配置独立 judge 的场景。
#[derive(Debug, Default, Clone, Copy)]
pub struct NoopGoalJudge;

impl GoalJudge for NoopGoalJudge {
    fn judge<'a>(
        &'a self,
        _context: GoalJudgeContext<'a>,
        _cancel: CancelToken,
    ) -> GoalFuture<'a, Result<GoalJudgeVerdict, GoalError>> {
        Box::pin(async {
            Ok(GoalJudgeVerdict {
                passed: true,
                reason: None,
            })
        })
    }
}

/// 基于模型的目标完成 judge。
pub struct ProviderGoalJudge {
    provider: Arc<dyn ChatProvider>,
    model: String,
}

impl ProviderGoalJudge {
    /// 使用 Provider 与模型构造 judge。
    pub fn new(provider: Arc<dyn ChatProvider>, model: impl Into<String>) -> Self {
        Self {
            provider,
            model: model.into(),
        }
    }
}

impl GoalJudge for ProviderGoalJudge {
    fn judge<'a>(
        &'a self,
        context: GoalJudgeContext<'a>,
        cancel: CancelToken,
    ) -> GoalFuture<'a, Result<GoalJudgeVerdict, GoalError>> {
        Box::pin(async move {
            let user = format!(
                "目标：\n{}\n\n模型报告的完成理由：\n{}\n\n请判断目标是否真正完成。",
                context.goal.objective, context.reason
            );
            let request = ChatRequest {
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
                .complete(request, cancel)
                .await
                .map_err(|error| GoalError::Judge(error.to_string()))?;
            parse_goal_verdict(response.content.as_deref().unwrap_or_default())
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

/// 解析 judge JSON；允许 ```json 代码块，其他格式一律失败。
pub fn parse_goal_verdict(content: &str) -> Result<GoalJudgeVerdict, GoalError> {
    let trimmed = content.trim();
    let json = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```"))
        .and_then(|rest| rest.strip_suffix("```"))
        .map(str::trim)
        .unwrap_or(trimmed);
    let raw: RawVerdict = serde_json::from_str(json)
        .map_err(|error| GoalError::Judge(format!("judge 输出不是合法 JSON：{error}")))?;
    Ok(GoalJudgeVerdict {
        passed: raw.passed,
        reason: raw.reason.filter(|reason| !reason.trim().is_empty()),
    })
}
