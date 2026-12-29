//! Agent 注册表：内置 ReAct Agent，并支持注册更多定义。

use std::collections::BTreeMap;
use std::sync::Arc;

use oc_protocol::AgentProfileDescriptor;
use oc_protocol::tools;

use crate::harness::driver::AgentLoop;

use super::ports::{Agent, AgentBuildContext};
use super::react::{ReActAgent, validate_definition};
use super::types::{AgentDefinition, AgentKind};

/// Agent 定义注册表。
#[derive(Debug, Clone, Default)]
pub struct AgentRegistry {
    definitions: BTreeMap<AgentKind, AgentDefinition>,
    profiles: BTreeMap<String, AgentDefinition>,
}

impl AgentRegistry {
    /// 内置注册表：默认 ReAct 定义与 explore/plan/review 画像。
    pub fn builtin() -> Self {
        let mut registry = Self::default();
        registry.register(AgentDefinition::react_default());
        registry.register_profile(profile(
            "explore",
            "探索专家",
            "只读检索代码与文档，不修改工作区",
            Some(vec![
                tools::READ_FILE,
                tools::LIST_DIR,
                tools::GLOB,
                tools::GREP,
                tools::WEB_FETCH,
                tools::WEB_SEARCH,
            ]),
        ));
        registry.register_profile(profile(
            "plan",
            "规划专家",
            "只读调研并维护待办与任务计划",
            Some(vec![
                tools::READ_FILE,
                tools::LIST_DIR,
                tools::GLOB,
                tools::GREP,
                tools::TODO_WRITE,
                tools::TASK_CREATE,
                tools::TASK_GET,
                tools::TASK_UPDATE,
                tools::TASK_LIST,
            ]),
        ));
        registry.register_profile(profile(
            "review",
            "审查专家",
            "只读审查代码、变更与文档",
            Some(vec![
                tools::READ_FILE,
                tools::LIST_DIR,
                tools::GLOB,
                tools::GREP,
                tools::WEB_FETCH,
                tools::WEB_SEARCH,
            ]),
        ));
        registry
    }

    /// 注册或替换定义：同时更新种类默认值与按 id 索引的画像。
    pub fn register(&mut self, definition: AgentDefinition) {
        self.profiles
            .insert(definition.id.clone(), definition.clone());
        self.definitions.insert(definition.kind, definition);
    }

    /// 仅注册或替换 Agent Profile，不改变种类默认定义。
    pub fn register_profile(&mut self, definition: AgentDefinition) {
        self.profiles.insert(definition.id.clone(), definition);
    }

    /// 列出全部定义（按种类排序，结果稳定）。
    pub fn definitions(&self) -> Vec<AgentDefinition> {
        self.definitions.values().cloned().collect()
    }

    /// 按种类取定义。
    pub fn definition(&self, kind: AgentKind) -> Option<&AgentDefinition> {
        self.definitions.get(&kind)
    }

    /// 按稳定画像 id 读取定义。
    pub fn profile(&self, id: &str) -> Option<&AgentDefinition> {
        self.profiles.get(id)
    }

    /// 按 id 排序列出全部画像。
    pub fn profiles(&self) -> Vec<AgentDefinition> {
        self.profiles.values().cloned().collect()
    }

    /// 转换为对外协议描述。
    pub fn descriptors(&self) -> Vec<AgentProfileDescriptor> {
        self.profiles
            .values()
            .map(|definition| AgentProfileDescriptor {
                id: definition.id.clone(),
                kind: definition.kind.as_str().to_owned(),
                name: definition.name.clone(),
                description: definition.description.clone(),
                allowed_tools: definition.allowed_tools.clone(),
                has_system_prompt: definition.system_prompt.is_some(),
            })
            .collect()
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

    /// 按画像 id 构建可运行循环。
    pub fn build_profile_loop(
        &self,
        id: &str,
        context: AgentBuildContext,
    ) -> Result<Arc<dyn AgentLoop>, String> {
        let definition = self
            .profiles
            .get(id)
            .ok_or_else(|| format!("未注册的 Agent Profile：{id}"))?
            .clone();
        validate_definition(&definition)?;
        Ok(Arc::new(ReActAgent::new(definition, context)).build_loop())
    }
}

fn profile(
    id: &str,
    name: &str,
    description: &str,
    allowed_tools: Option<Vec<&str>>,
) -> AgentDefinition {
    AgentDefinition {
        id: id.to_owned(),
        kind: AgentKind::ReAct,
        name: name.to_owned(),
        description: description.to_owned(),
        strategy: oc_agent::LoopStrategy::ReAct,
        system_prompt: None,
        allowed_tools: allowed_tools.map(|names| {
            names
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<String>>()
        }),
    }
}
