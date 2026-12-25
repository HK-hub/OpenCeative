//! 状态机阶段与工具结果值对象。

use oc_protocol::ToolTicket;
use serde::{Deserialize, Serialize};

const PHASE_READY: &str = "ready";
const PHASE_AWAITING_MODEL: &str = "awaiting_model";
const PHASE_TOOLS_READY: &str = "tools_ready";
const PHASE_AWAITING_TOOL_RESULTS: &str = "awaiting_tool_results";
const PHASE_COMPLETED: &str = "completed";
const PHASE_CANCELLED: &str = "cancelled";
const PHASE_FAILED: &str = "failed";

/// 工具执行完成后回传给状态机的结果。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResult {
    /// 对应的单次工具 ticket 标识。
    pub ticket_id: String,
    /// 工具输出或错误文本。
    pub output: String,
    /// 工具是否以错误状态结束。
    pub is_error: bool,
}

/// `AgentRun` 的显式阶段；序列化后可用于跨进程恢复。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum RunPhase {
    /// 已就绪，可发起下一次模型调用。
    Ready,
    /// 正在等待指定序号的模型响应。
    AwaitingModel {
        /// 从 1 开始的模型调用序号。
        step: u32,
    },
    /// 模型已返回 ticket，等待 driver 接管为工具执行步骤。
    ToolsReady {
        /// 待执行的工具 ticket 批次。
        tickets: Vec<ToolTicket>,
    },
    /// 工具正在执行，等待全部 ticket 返回结果。
    AwaitingToolResults {
        /// 尚未返回结果的 ticket 标识列表。
        pending: Vec<String>,
    },
    /// 已得到最终答复，等待交付一次 `Done` 步骤。
    Completed,
    /// 运行已被用户或调度器取消。
    Cancelled,
    /// 运行因预算或策略失败终止。
    Failed {
        /// 面向诊断的失败原因，不得包含密钥或敏感内容。
        reason: String,
    },
}

impl RunPhase {
    /// 返回稳定的阶段名，仅用于错误诊断，不参与协议持久化格式。
    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Ready => PHASE_READY,
            Self::AwaitingModel { .. } => PHASE_AWAITING_MODEL,
            Self::ToolsReady { .. } => PHASE_TOOLS_READY,
            Self::AwaitingToolResults { .. } => PHASE_AWAITING_TOOL_RESULTS,
            Self::Completed => PHASE_COMPLETED,
            Self::Cancelled => PHASE_CANCELLED,
            Self::Failed { .. } => PHASE_FAILED,
        }
    }
}
