//! 默认工具结果治理：超限时写入 SpillStore 并返回摘要与引用。

use std::sync::Arc;

use crate::domain::repositories::SpillRepository;
use crate::harness::error::HarnessError;
use crate::harness::tools::ToolOutput;

use super::ports::ToolResultPolicy;
use super::types::ToolExecutionFuture;

const TRUNCATED_SUFFIX: &str = "\n...[输出已截断]";
const SPILL_REFERENCE_PREFIX: &str = "\n...[输出已截断，完整内容引用：";
const SPILL_REFERENCE_SUFFIX: &str = "]";
const SPILL_ID_PREFIX: &str = "spill:";

/// 默认结果治理：超限时写入 SpillStore 并返回摘要与引用。
pub struct DefaultToolResultPolicy {
    max_chars: usize,
    spill: Option<Arc<dyn SpillRepository>>,
}

impl DefaultToolResultPolicy {
    /// 创建结果治理策略。
    pub fn new(max_chars: usize, spill: Option<Arc<dyn SpillRepository>>) -> Self {
        Self { max_chars, spill }
    }
}

impl ToolResultPolicy for DefaultToolResultPolicy {
    fn apply(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>> {
        Box::pin(async move {
            if output.content.chars().count() <= self.max_chars {
                return Ok(output);
            }
            let mut truncated: String = output.content.chars().take(self.max_chars).collect();
            if let Some(spill_store) = &self.spill {
                let spill = spill_store
                    .save(Some(&session_id), &tool_name, output.content)
                    .await?;
                truncated.push_str(SPILL_REFERENCE_PREFIX);
                truncated.push_str(SPILL_ID_PREFIX);
                truncated.push_str(&spill.id);
                truncated.push_str(SPILL_REFERENCE_SUFFIX);
            } else {
                truncated.push_str(TRUNCATED_SUFFIX);
            }
            Ok(ToolOutput {
                content: truncated,
                is_error: output.is_error,
            })
        })
    }
}
