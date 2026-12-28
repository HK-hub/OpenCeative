//! Agent 注册表：内置 ReAct Agent，并支持注册更多定义。

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::harness::driver::AgentLoop;

use super::ports::{Agent, AgentBuildContext};
use super::react::{ReActAgent, validate_definition};
use super::types::{AgentDefinition, AgentKind};

/// Agent 定义注册表。
#[derive(Debug, Clone, Default)]
pub struct AgentRegistry {
    definitions: BTreeMap<AgentKind, AgentDefinition>,
}

impl AgentRegistry {
    /// 内置注册表：只包含默认 ReAct Agent。
    pub fn builtin() -> Self {
        let mut registry = Self::default();
        registry.register(AgentDefinition::react_default());
        registry
    }

    /// 注册或替换定义；同一种类只保留一条规范定义。
    pub fn register(&mut self, definition: AgentDefinition) {
        self.definitions.insert(definition.kind, definition);
    }

    /// 列出全部定义（按种类排序，结果稳定）。
    pub fn definitions(&self) -> Vec<AgentDefinition> {
        self.definitions.values().cloned().collect()
    }

    /// 按种类取定义。
    pub fn definition(&self, kind: AgentKind) -> Option<&AgentDefinition> {
        self.definitions.get(&kind)
    }

    /// 按种类构建 Agent；上下文不匹配或定义非法时返回错误信息。
    pub fn build_agent(
        &self,
        kind: AgentKind,
        context: AgentBuildContext,
    ) -> Result<Arc<dyn Agent>, String> {
        let definition = self
            .definitions
            .get(&kind)
            .ok_or_else(|| format!("未注册的 Agent 种类：{}", kind.as_str()))?
            .clone();
        validate_definition(&definition)?;
        Ok(Arc::new(ReActAgent::new(definition, context)))
    }

    /// 按种类直接构建可运行循环。
    pub fn build_loop(
        &self,
        kind: AgentKind,
        context: AgentBuildContext,
    ) -> Result<Arc<dyn AgentLoop>, String> {
        Ok(self.build_agent(kind, context)?.build_loop())
    }
}
