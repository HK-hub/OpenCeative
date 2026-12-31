//! 默认工具结果治理：超限时写入 SpillStore 并返回摘要与引用。

use std::sync::Arc;

use crate::domain::repositories::SpillRepository;
use crate::harness::error::HarnessError;
use crate::harness::settings::SettingsProvider;
use crate::harness::tools::ToolOutput;

use super::ports::ToolResultPolicy;
use super::types::ToolExecutionFuture;

const TRUNCATED_SUFFIX: &str = "\n...[输出已截断]";
const SPILL_REFERENCE_PREFIX: &str = "\n...[输出已截断，完整内容引用：";
const SPILL_REFERENCE_SUFFIX: &str = "]";
const SPILL_ID_PREFIX: &str = "spill:";
const SPILL_HINT_SUFFIX: &str = "（可用 read_spill 工具按 id 分页读取完整内容）";

/// 默认结果治理：超限时写入 SpillStore 并返回摘要与引用。
pub struct DefaultToolResultPolicy {
    limit: OutputLimit,
    spill: Option<Arc<dyn SpillRepository>>,
}

enum OutputLimit {
    Fixed(usize),
    Live(Arc<dyn SettingsProvider>),
}

impl DefaultToolResultPolicy {
    /// 创建固定上限的结果治理策略（测试或固定配置）。
    pub fn new(max_chars: usize, spill: Option<Arc<dyn SpillRepository>>) -> Self {
        Self {
            limit: OutputLimit::Fixed(max_chars.max(1)),
            spill,
        }
    }

    /// 创建读取运行期设置的结果治理策略；每次应用读取当前快照上限。
    pub fn live(
        settings: Arc<dyn SettingsProvider>,
        spill: Option<Arc<dyn SpillRepository>>,
    ) -> Self {
        Self {
            limit: OutputLimit::Live(settings),
            spill,
        }
    }

    fn max_chars(&self) -> usize {
        match &self.limit {
            OutputLimit::Fixed(max_chars) => *max_chars,
            OutputLimit::Live(settings) => settings.snapshot().max_tool_output_chars.max(1),
        }
    }

    async fn apply_limited(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
        max_chars: usize,
    ) -> Result<ToolOutput, HarnessError> {
        if output.content.chars().count() <= max_chars {
            return Ok(output);
        }
        let mut truncated: String = output.content.chars().take(max_chars).collect();
        if let Some(spill_store) = &self.spill {
            let spill = spill_store
                .save(Some(&session_id), &tool_name, output.content)
                .await?;
            truncated.push_str(SPILL_REFERENCE_PREFIX);
            truncated.push_str(SPILL_ID_PREFIX);
            truncated.push_str(&spill.id);
            truncated.push_str(SPILL_REFERENCE_SUFFIX);
            truncated.push_str(SPILL_HINT_SUFFIX);
        } else {
            truncated.push_str(TRUNCATED_SUFFIX);
        }
        Ok(ToolOutput {
            content: truncated,
            is_error: output.is_error,
            attachments: output.attachments,
        })
    }
}

impl ToolResultPolicy for DefaultToolResultPolicy {
    fn apply(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>> {
        let max_chars = self.max_chars();
        Box::pin(self.apply_limited(session_id, tool_name, output, max_chars))
    }

    fn apply_with_limit(
        &self,
        session_id: String,
        tool_name: String,
        output: ToolOutput,
        max_chars: usize,
    ) -> ToolExecutionFuture<'_, Result<ToolOutput, HarnessError>> {
        Box::pin(self.apply_limited(session_id, tool_name, output, max_chars.max(1)))
    }
}
