//! ReActAgent 构建器：对齐 rig `AgentBuilder` 的链式配置体验。

use crate::harness::driver::AgentLoop;
use std::sync::Arc;

use super::core::ReActCore;
use super::ports::{Agent, AgentBuildContext};
use super::react::ReActAgent;
use super::types::{AgentDefinition, AgentKind};

/// ReActAgent 构建器。
pub struct ReActAgentBuilder {
    definition: AgentDefinition,
    context: AgentBuildContext,
}

impl ReActAgentBuilder {
    /// 以默认 ReAct 定义与上下文启动构建器。
    pub fn new(context: AgentBuildContext) -> Self {
        Self {
            definition: AgentDefinition::react_default(),
            context,
        }
    }

    /// 替换完整定义。
    pub fn definition(mut self, definition: AgentDefinition) -> Self {
        self.definition = definition;
        self
    }

    /// 设置系统提示词覆盖。
    pub fn system_prompt(mut self, prompt: impl Into<String>) -> Self {
        self.definition.system_prompt = Some(prompt.into());
        self
    }

    /// 设置工具白名单。
    pub fn allowed_tools(mut self, tools: Vec<String>) -> Self {
        self.definition.allowed_tools = Some(tools);
        self
    }

    /// 设置展示名称。
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.definition.name = name.into();
        self
    }

    /// 构建 Agent。
    pub fn build(self) -> ReActAgent {
        ReActAgent::from_core(ReActCore::new(self.definition, self.context))
    }

    /// 直接构建可运行循环。
    pub fn build_loop(self) -> Arc<dyn AgentLoop> {
        self.build().build_loop()
    }

    /// 返回构造成果的种类（始终为 ReAct）。
    pub fn kind(&self) -> AgentKind {
        AgentKind::ReAct
    }
}
