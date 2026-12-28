//! 子代理配置：开关、嵌套深度、并发、模型调用预算与等待上限。

use serde::{Deserialize, Serialize};

/// 默认允许的委派深度：根会话可委派 1 层（子代理不可再委派）。
pub const DEFAULT_SUBAGENT_MAX_DEPTH: u32 = 1;
/// 委派深度硬上限。
pub const MAX_SUBAGENT_MAX_DEPTH: u32 = 16;
/// 默认并发子代理数量上限。
pub const DEFAULT_SUBAGENT_MAX_CONCURRENT: usize = 4;
/// 并发子代理硬上限。
pub const MAX_SUBAGENT_MAX_CONCURRENT: usize = 16;
/// 默认单个子代理模型调用预算。
pub const DEFAULT_SUBAGENT_MAX_MODEL_CALLS: u32 = 16;
/// 单个子代理模型调用预算硬上限。
pub const MAX_SUBAGENT_MAX_MODEL_CALLS: u32 = 64;
/// 默认单次等待后台子代理的上限（毫秒）。
pub const DEFAULT_SUBAGENT_MAX_WAIT_MS: u64 = 30_000;
/// 单次等待后台子代理的下限（毫秒）。
pub const MIN_SUBAGENT_MAX_WAIT_MS: u64 = 100;
/// 单次等待后台子代理的硬上限（毫秒）。
pub const MAX_SUBAGENT_MAX_WAIT_MS: u64 = 600_000;

/// 子代理运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentSettings {
    /// 是否启用子代理委派与管理工具。
    pub enabled: bool,
    /// 最大委派深度（0 禁止委派；根会话为 0，子代理逐层 +1）。
    pub max_depth: u32,
    /// 同时运行的子代理数量上限。
    pub max_concurrent: usize,
    /// 单个子代理 run 的模型调用次数上限（与 `agent.max_model_calls` 取较小值）。
    pub max_model_calls: u32,
    /// 单次 `subagent_wait` 等待上限（毫秒）。
    pub max_wait_ms: u64,
}

impl Default for SubagentSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            max_depth: DEFAULT_SUBAGENT_MAX_DEPTH,
            max_concurrent: DEFAULT_SUBAGENT_MAX_CONCURRENT,
            max_model_calls: DEFAULT_SUBAGENT_MAX_MODEL_CALLS,
            max_wait_ms: DEFAULT_SUBAGENT_MAX_WAIT_MS,
        }
    }
}

impl SubagentSettings {
    /// 校验范围。
    pub fn validate(&self) -> Result<(), String> {
        if self.max_depth > MAX_SUBAGENT_MAX_DEPTH {
            return Err(format!(
                "subagent.max_depth 必须在 0..={MAX_SUBAGENT_MAX_DEPTH} 之间"
            ));
        }
        if self.max_concurrent == 0 || self.max_concurrent > MAX_SUBAGENT_MAX_CONCURRENT {
            return Err(format!(
                "subagent.max_concurrent 必须在 1..={MAX_SUBAGENT_MAX_CONCURRENT} 之间"
            ));
        }
        if self.max_model_calls == 0 || self.max_model_calls > MAX_SUBAGENT_MAX_MODEL_CALLS {
            return Err(format!(
                "subagent.max_model_calls 必须在 1..={MAX_SUBAGENT_MAX_MODEL_CALLS} 之间"
            ));
        }
        if self.max_wait_ms < MIN_SUBAGENT_MAX_WAIT_MS
            || self.max_wait_ms > MAX_SUBAGENT_MAX_WAIT_MS
        {
            return Err(format!(
                "subagent.max_wait_ms 必须在 {MIN_SUBAGENT_MAX_WAIT_MS}..={MAX_SUBAGENT_MAX_WAIT_MS} 之间"
            ));
        }
        Ok(())
    }
}
