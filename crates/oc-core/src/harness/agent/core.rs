//! ReAct 运行时内核：把「定义 + 端口上下文」装配成 `AgentLoop`。
//!
//! 其他 Agent 类型不继承具体 Agent 结构体，而是组合 [`ReActCore`] 并覆写
//! 所需部分（Rust 中组合优于继承；与 rig `AgentBuilder`/AgentScope `Agent`
//! 的「配置化 Agent + 可替换运行时」思路一致）。

use std::sync::Arc;

use crate::harness::driver::{AgentLoop, AgentLoopDeps, StateMachineAgentLoop};
use crate::harness::settings::{SettingsProvider, TransformedSettings};

use super::ports::AgentBuildContext;
use super::scoped_tools::ScopedToolRegistry;
use super::types::AgentDefinition;

/// 可复用的 ReAct 运行时内核。
pub struct ReActCore {
    definition: AgentDefinition,
    context: AgentBuildContext,
}

impl ReActCore {
    /// 以定义与端口上下文创建内核。
    pub fn new(definition: AgentDefinition, context: AgentBuildContext) -> Self {
        Self {
            definition,
            context,
        }
    }

    /// 定义引用。
    pub fn definition(&self) -> &AgentDefinition {
        &self.definition
    }

    /// 构造生效设置提供者：定义里的系统提示词覆盖在每次读取时应用。
    pub fn effective_settings(&self) -> Arc<dyn SettingsProvider> {
        let prompt = self.definition.system_prompt.clone();
        let base = Arc::clone(&self.context.settings);
        Arc::new(TransformedSettings::new(base, move |settings| {
            if let Some(prompt) = &prompt {
                settings.prompt_override = Some(prompt.clone());
            }
        }))
    }

    /// 构建运行时循环：工具表按白名单过滤，其余端口原样注入。
    pub fn build_loop(&self) -> Arc<dyn AgentLoop> {
        let tools = Arc::new(ScopedToolRegistry::new(
            Arc::clone(&self.context.tools),
            self.definition.allowed_tools.clone(),
        ));
        Arc::new(StateMachineAgentLoop::with_runtime(
            AgentLoopDeps {
                repositories: self.context.repositories.clone(),
                provider: Arc::clone(&self.context.provider),
                tools,
                policy: Arc::clone(&self.context.policy),
                approvals: Arc::clone(&self.context.approvals),
                settings: self.effective_settings(),
                hooks: Arc::clone(&self.context.hooks),
            },
            Arc::clone(&self.context.runtime),
        ))
    }
}
