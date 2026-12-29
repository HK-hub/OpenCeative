//! 记忆条目、写入草稿、检索请求与命中值对象。

use super::types::{MemoryKind, MemoryScope, MemorySource, MemoryTrust};

/// 已持久化的记忆条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryEntry {
    /// 记忆唯一标识。
    pub id: String,
    /// 作用域。
    pub scope: MemoryScope,
    /// 作用域标识：用户级固定为 `user`，项目级为工作区路径，会话级为会话 id。
    pub scope_id: String,
    /// 记忆类型。
    pub kind: MemoryKind,
    /// 记忆正文。
    pub content: String,
    /// 重要性，取值 1..=5。
    pub importance: u8,
    /// 是否每轮强制召回。
    pub pinned: bool,
    /// 写入来源。
    pub source: MemorySource,
    /// 可信度。
    pub trust: MemoryTrust,
    /// 产生该记忆的会话标识（可为空）。
    pub session_id: Option<String>,
    /// 创建时间（毫秒时间戳）。
    pub created_at_ms: u64,
    /// 最近更新时间（毫秒时间戳）。
    pub updated_at_ms: u64,
    /// 最近一次被召回的时间（毫秒时间戳）。
    pub last_used_at_ms: Option<u64>,
    /// 被召回次数。
    pub use_count: u32,
    /// 检索阶段计算的语义相似度（千分比 0..=1000）；仅内存态，不落库。
    pub semantic_score_permille: Option<u16>,
}

/// 待写入的记忆草稿；`upsert` 按「作用域 + 作用域标识 + 内容哈希」去重。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryDraft {
    /// 作用域。
    pub scope: MemoryScope,
    /// 作用域标识。
    pub scope_id: String,
    /// 记忆类型。
    pub kind: MemoryKind,
    /// 记忆正文（已经过写入策略校验与脱敏）。
    pub content: String,
    /// 重要性，取值 1..=5。
    pub importance: u8,
    /// 是否每轮强制召回。
    pub pinned: bool,
    /// 写入来源。
    pub source: MemorySource,
    /// 可信度。
    pub trust: MemoryTrust,
    /// 产生该记忆的会话标识。
    pub session_id: Option<String>,
}

/// 记忆列举过滤条件。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MemoryFilter {
    /// 允许的作用域与作用域标识组合；为空表示不过滤。
    pub scopes: Vec<(MemoryScope, String)>,
    /// 只返回指定类型；为空表示不过滤。
    pub kinds: Vec<MemoryKind>,
    /// 最大返回条数。
    pub limit: Option<usize>,
}

/// 记忆检索请求。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryQuery {
    /// 允许的作用域与作用域标识组合。
    pub scopes: Vec<(MemoryScope, String)>,
    /// 词面检索词；为空时只返回 pinned 条目。
    pub terms: Vec<String>,
    /// 最终返回条数上限。
    pub limit: usize,
    /// 是否返回 pinned 条目。
    pub include_pinned: bool,
    /// 当前时间（毫秒时间戳），用于衰减计算。
    pub now_ms: u64,
}

/// 检索命中：条目与其综合得分。
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryHit {
    /// 命中的条目。
    pub entry: MemoryEntry,
    /// 综合得分，数值越大越优先。
    pub score: f32,
}

/// 注入上下文用的记忆片段。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySnippet {
    /// 来源记忆标识。
    pub id: String,
    /// 作用域。
    pub scope: MemoryScope,
    /// 记忆类型。
    pub kind: MemoryKind,
    /// 注入正文。
    pub content: String,
}
