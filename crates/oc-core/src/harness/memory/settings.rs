//! 记忆配置：开关、召回上限与写入约束。

use serde::{Deserialize, Serialize};

/// 召回默认条数。
pub const DEFAULT_MEMORY_RECALL_TOP_K: usize = 5;
/// 召回默认注入 token 上限。
pub const DEFAULT_MEMORY_RECALL_MAX_TOKENS: u64 = 800;
/// 单条记忆默认最大字符数。
pub const DEFAULT_MEMORY_MAX_CONTENT_CHARS: usize = 2_000;
/// 衰减默认半衰期（天）。
pub const DEFAULT_MEMORY_DECAY_HALF_LIFE_DAYS: u32 = 30;
/// 召回条数上限。
pub const MAX_MEMORY_RECALL_TOP_K: usize = 50;
/// 单条记忆字符数上限。
pub const MAX_MEMORY_CONTENT_CHARS: usize = 20_000;
/// 自动提炼默认最多写入条数。
pub const DEFAULT_MEMORY_AUTO_EXTRACT_MAX_ITEMS: usize = 5;

/// 记忆子系统运行设置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemorySettings {
    /// 是否启用记忆召回与注入。
    pub enabled: bool,
    /// 是否允许通过 `remember`/`forget` 工具写入与删除记忆。
    pub write_enabled: bool,
    /// 每次召回注入的最大条数。
    pub recall_top_k: usize,
    /// 每次召回注入的最大 token 预算。
    pub recall_max_tokens: u64,
    /// 单条记忆允许的最大字符数。
    pub max_content_chars: usize,
    /// 时间衰减半衰期（天）。
    pub decay_half_life_days: u32,
    /// 是否在 turn 结束后自动提炼长期记忆。
    pub auto_extract_enabled: bool,
    /// 单次自动提炼最多写入条数。
    pub auto_extract_max_items: usize,
}

impl Default for MemorySettings {
    fn default() -> Self {
        Self {
            enabled: true,
            write_enabled: true,
            recall_top_k: DEFAULT_MEMORY_RECALL_TOP_K,
            recall_max_tokens: DEFAULT_MEMORY_RECALL_MAX_TOKENS,
            max_content_chars: DEFAULT_MEMORY_MAX_CONTENT_CHARS,
            decay_half_life_days: DEFAULT_MEMORY_DECAY_HALF_LIFE_DAYS,
            auto_extract_enabled: false,
            auto_extract_max_items: DEFAULT_MEMORY_AUTO_EXTRACT_MAX_ITEMS,
        }
    }
}

impl MemorySettings {
    /// 校验跨字段约束。
    pub fn validate(&self) -> Result<(), String> {
        if self.recall_top_k == 0 || self.recall_top_k > MAX_MEMORY_RECALL_TOP_K {
            return Err(format!(
                "memory.recall.top_k 必须在 1..={MAX_MEMORY_RECALL_TOP_K} 之间"
            ));
        }
        if self.recall_max_tokens == 0 {
            return Err("memory.recall.max_tokens 必须大于 0".to_owned());
        }
        if self.max_content_chars == 0 || self.max_content_chars > MAX_MEMORY_CONTENT_CHARS {
            return Err(format!(
                "memory.max_content_chars 必须在 1..={MAX_MEMORY_CONTENT_CHARS} 之间"
            ));
        }
        if self.decay_half_life_days == 0 {
            return Err("memory.decay_half_life_days 必须大于 0".to_owned());
        }
        if self.auto_extract_max_items == 0 || self.auto_extract_max_items > 8 {
            return Err("memory.auto_extract_max_items 必须在 1..=8 之间".to_owned());
        }
        Ok(())
    }
}
