//! 摘要生成端口与基于 ChatProvider 的默认实现。

use std::sync::Arc;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ChatMessage, ChatProvider, ChatRequest, ProviderError, TokenUsage};

use super::types::{CompactionError, CompactionFuture};

const COMPACTION_SYSTEM_PROMPT: &str = "你是会话上下文压缩器。仅基于用户/助手对话与工具结果生成准确、可继续工作的中文摘要，不要抄写或重复项目指令、环境信息、技能索引。请按以下结构保留事实：1) 目标与约束；2) 已确认决策；3) 读取或修改过的关键文件；4) 关键命令与结果；5) 未决问题；6) 下一步。不要编造未发生的事实。";
const COMPACTION_INSTRUCTIONS_HEADER: &str = "\n\n额外压缩指引：\n";

/// 摘要输入。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryInput {
    /// 摘要模型标识。
    pub model: String,
    /// 已渲染并截断的对话转录文本。
    pub transcript: String,
    /// 额外压缩指引。
    pub instructions: Option<String>,
}

/// 摘要输出。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SummaryOutput {
    /// 生成的摘要文本。
    pub summary: String,
    /// 摘要模型用量。
    pub usage: TokenUsage,
    /// 实际使用的模型。
    pub model: String,
}

/// 摘要生成策略端口。
pub trait SummaryGenerator: Send + Sync {
    /// 根据转录文本生成摘要。
    fn summarize(
        &self,
        input: SummaryInput,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<SummaryOutput, CompactionError>>;
}

/// 基于 [`ChatProvider`] 的默认摘要生成器。
pub struct ProviderSummaryGenerator {
    provider: Arc<dyn ChatProvider>,
    system_prompt: String,
}

impl ProviderSummaryGenerator {
    /// 使用模型 Provider 创建摘要生成器。
    pub fn new(provider: Arc<dyn ChatProvider>) -> Self {
        Self {
            provider,
            system_prompt: COMPACTION_SYSTEM_PROMPT.to_owned(),
        }
    }

    /// 覆盖摘要系统提示词。
    pub fn with_system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.system_prompt = prompt.into();
        self
    }
}

impl SummaryGenerator for ProviderSummaryGenerator {
    fn summarize(
        &self,
        input: SummaryInput,
        cancel: CancelToken,
    ) -> CompactionFuture<'_, Result<SummaryOutput, CompactionError>> {
        Box::pin(async move {
            let user_content = compose_user_content(&input);
            let request = ChatRequest {
                model: input.model.clone(),
                messages: vec![
                    ChatMessage::system(self.system_prompt.clone()),
                    ChatMessage::user(user_content),
                ],
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: None,
            };
            let response = self
                .provider
                .complete(request, cancel)
                .await
                .map_err(|error| match error {
                    ProviderError::Cancelled => CompactionError::Cancelled,
                    other => CompactionError::Summary(other.to_string()),
                })?;
            let summary = response.content.unwrap_or_default().trim().to_owned();
            if summary.is_empty() {
                return Err(CompactionError::EmptySummary);
            }
            Ok(SummaryOutput {
                summary,
                usage: response.usage,
                model: input.model,
            })
        })
    }
}

fn compose_user_content(input: &SummaryInput) -> String {
    let mut user_content = input.transcript.clone();
    if let Some(instructions) = &input.instructions
        && !instructions.trim().is_empty()
    {
        user_content.push_str(COMPACTION_INSTRUCTIONS_HEADER);
        user_content.push_str(instructions);
    }
    user_content
}
