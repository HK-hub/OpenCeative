//! 摘要生成端口与基于 ChatProvider 的默认实现。

use std::sync::Arc;

use crate::harness::execution::CancelToken;
use crate::harness::provider::{ChatMessage, ChatProvider, ChatRequest, ProviderError, TokenUsage};

use super::types::{CompactionError, CompactionFuture};

const COMPACTION_SYSTEM_PROMPT: &str = "你是会话上下文压缩器。仅基于用户/助手对话与工具结果生成准确、可继续工作的中文摘要，不要抄写或重复项目指令、环境信息、技能索引。请按以下结构保留事实：1) 目标与约束；2) 已确认决策；3) 读取或修改过的关键文件；4) 关键命令与结果；5) 未决问题；6) 下一步。不要编造未发生的事实。";
const COMPACTION_INSTRUCTIONS_HEADER: &str = "\n\n额外压缩指引：\n";
const COMPACTION_SCHEMA_HINT: &str = "\n\n优先返回 JSON 对象（无法返回 JSON 时返回同等结构 Markdown）：{\"goal\":\"目标与约束\",\"decisions\":[\"已确认决策\"],\"files\":[\"关键文件\"],\"commands\":[\"关键命令与结果\"],\"open_questions\":[\"未决问题\"],\"next_steps\":[\"下一步\"]}。";
const FIELD_GOAL: (&str, &str) = ("goal", "## 目标与约束");
const FIELD_DECISIONS: (&str, &str) = ("decisions", "## 已确认决策");
const FIELD_FILES: (&str, &str) = ("files", "## 关键文件");
const FIELD_COMMANDS: (&str, &str) = ("commands", "## 关键命令与结果");
const FIELD_OPEN_QUESTIONS: (&str, &str) = ("open_questions", "## 未决问题");
const FIELD_NEXT_STEPS: (&str, &str) = ("next_steps", "## 下一步");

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
            system_prompt: format!("{COMPACTION_SYSTEM_PROMPT}{COMPACTION_SCHEMA_HINT}"),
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
                reasoning_effort: None,
            };
            let response = self
                .provider
                .complete(request, cancel)
                .await
                .map_err(|error| match error {
                    ProviderError::Cancelled => CompactionError::Cancelled,
                    other => CompactionError::Summary(other.to_string()),
                })?;
            let raw = response.content.unwrap_or_default();
            let summary = normalize_summary(&raw);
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

#[derive(Debug, serde::Deserialize)]
#[serde(untagged)]
enum SummaryValue {
    Text(String),
    List(Vec<String>),
}

#[derive(Debug, Default, serde::Deserialize)]
struct StructuredSummary {
    #[serde(default)]
    goal: Option<SummaryValue>,
    #[serde(default)]
    decisions: Option<SummaryValue>,
    #[serde(default)]
    files: Option<SummaryValue>,
    #[serde(default)]
    commands: Option<SummaryValue>,
    #[serde(default)]
    open_questions: Option<SummaryValue>,
    #[serde(default)]
    next_steps: Option<SummaryValue>,
}

fn normalize_summary(raw: &str) -> String {
    let trimmed = raw.trim();
    let Ok(structured) = serde_json::from_str::<StructuredSummary>(trimmed) else {
        return trimmed.to_owned();
    };
    let mut output = String::new();
    for (value, (_, heading)) in [
        (structured.goal, FIELD_GOAL),
        (structured.decisions, FIELD_DECISIONS),
        (structured.files, FIELD_FILES),
        (structured.commands, FIELD_COMMANDS),
        (structured.open_questions, FIELD_OPEN_QUESTIONS),
        (structured.next_steps, FIELD_NEXT_STEPS),
    ] {
        let entries = summary_entries(value);
        if entries.is_empty() {
            continue;
        }
        if !output.is_empty() {
            output.push('\n');
        }
        output.push_str(heading);
        output.push('\n');
        for entry in entries {
            output.push_str("- ");
            output.push_str(&entry);
            output.push('\n');
        }
    }
    if output.trim().is_empty() {
        trimmed.to_owned()
    } else {
        output.trim_end().to_owned()
    }
}

fn summary_entries(value: Option<SummaryValue>) -> Vec<String> {
    match value {
        Some(SummaryValue::Text(text)) => {
            let trimmed = text.trim();
            if trimmed.is_empty() {
                Vec::new()
            } else {
                vec![trimmed.to_owned()]
            }
        }
        Some(SummaryValue::List(items)) => items
            .into_iter()
            .map(|item| item.trim().to_owned())
            .filter(|item| !item.is_empty())
            .collect(),
        None => Vec::new(),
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
