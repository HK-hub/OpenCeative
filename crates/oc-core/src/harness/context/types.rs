//! 上下文组装请求与投影值对象。

use oc_protocol::{Compaction, MessageNode, SessionGoal, TodoItem};

use crate::harness::memory::MemorySnippet;
use crate::harness::provider::{ChatMessage, ToolDefinition};
use crate::harness::skills::SkillMetadata;

use super::environment::EnvironmentContext;
use super::instructions::ProjectInstructions;

/// 一次上下文组装请求。
pub struct ContextRequest<'a> {
    /// 系统提示词。
    pub system_prompt: &'a str,
    /// 会话全部原始消息。
    pub messages: &'a [MessageNode],
    /// 最近一次压缩记录。
    pub compaction: Option<&'a Compaction>,
    /// 暴露给模型的工具声明。
    pub tools: &'a [ToolDefinition],
    /// 已召回的长期记忆片段（由 Driver 在组装前检索）。
    pub memory: &'a [MemorySnippet],
    /// 可用技能索引（渐进式披露第一层；正文需模型调用 `load_skill` 获取）。
    pub skills: &'a [SkillMetadata],
    /// 因预算未列入技能索引的技能数量。
    pub omitted_skills: usize,
    /// 项目指令（AGENTS.md 等）。
    pub project_instructions: Option<&'a ProjectInstructions>,
    /// 当前环境快照。
    pub environment: Option<&'a EnvironmentContext>,
    /// 当前会话待办清单。
    pub todos: &'a [TodoItem],
    /// 当前会话目标（Goal）；无目标时为 `None`。
    pub goal: Option<&'a SessionGoal>,
}

/// 组装后的模型上下文投影。
#[derive(Debug, Clone, PartialEq)]
pub struct ContextProjection {
    /// 投影后的消息序列。
    pub messages: Vec<ChatMessage>,
    /// 当前投影的 token 估算。
    pub estimated_tokens: u64,
}
