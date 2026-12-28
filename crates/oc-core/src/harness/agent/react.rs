//! ReAct Agent：标准实现，组合 [`super::core::ReActCore`] 提供 `Agent` 行为。

use std::sync::Arc;

use crate::harness::driver::AgentLoop;

use super::core::ReActCore;
use super::ports::Agent;
use super::types::{AgentDefinition, AgentKind};

/// 标准 ReAct Agent。
pub struct ReActAgent {
    core: ReActCore,
}

impl ReActAgent {
    /// 以定义与端口上下文创建 Agent（等价于 `ReActAgentBuilder`）。
    pub fn new(definition: AgentDefinition, context: super::ports::AgentBuildContext) -> Self {
        Self::from_core(ReActCore::new(definition, context))
    }

    /// 以内核创建 Agent；供构建器与其他 Agent 复用。
    pub fn from_core(core: ReActCore) -> Self {
        Self { core }
    }
}

impl Agent for ReActAgent {
    fn kind(&self) -> AgentKind {
        AgentKind::ReAct
    }

    fn definition(&self) -> &AgentDefinition {
        self.core.definition()
    }

    fn build_loop(&self) -> Arc<dyn AgentLoop> {
        self.core.build_loop()
    }
}

/// 校验定义：ReAct 种类必须使用 ReAct 策略。
pub fn validate_definition(definition: &AgentDefinition) -> Result<(), String> {
    if definition.id.trim().is_empty() {
        return Err("Agent 定义缺少 id".to_owned());
    }
    match (definition.kind, definition.strategy) {
        (AgentKind::ReAct, oc_agent::LoopStrategy::ReAct) => Ok(()),
    }
}
