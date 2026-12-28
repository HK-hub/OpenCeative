//! Agent 种类与定义（声明式数据，可持久化/可被 GUI/SDK 读取）。

use oc_agent::LoopStrategy;
use serde::{Deserialize, Serialize};

const KIND_REACT: &str = "react";
const DEFAULT_REACT_ID: &str = "react";
const DEFAULT_REACT_NAME: &str = "ReAct Agent";
const DEFAULT_REACT_DESCRIPTION: &str = "标准 ReAct 循环：推理、调用工具、回灌观察结果";

/// Agent 种类标识。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    /// 标准 ReAct Agent。
    ReAct,
}

impl AgentKind {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReAct => KIND_REACT,
        }
    }

    /// 解析配置值。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            KIND_REACT => Some(Self::ReAct),
            _ => None,
        }
    }
}

/// Agent 定义：决定系统提示词覆盖、工具白名单与循环策略。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentDefinition {
    /// 稳定标识（同一时刻唯一）。
    pub id: String,
    /// 种类。
    pub kind: AgentKind,
    /// 展示名称。
    pub name: String,
    /// 用途说明。
    pub description: String,
    /// 循环策略。
    pub strategy: LoopStrategy,
    /// 系统提示词覆盖；`None` 表示使用全局 `HarnessSettings::system_prompt`。
    pub system_prompt: Option<String>,
    /// 允许使用的工具名白名单；`None` 表示不限制。
    pub allowed_tools: Option<Vec<String>>,
}

impl AgentDefinition {
    /// 内置 ReAct Agent 定义：不覆盖提示词、不限制工具。
    pub fn react_default() -> Self {
        Self {
            id: DEFAULT_REACT_ID.to_owned(),
            kind: AgentKind::ReAct,
            name: DEFAULT_REACT_NAME.to_owned(),
            description: DEFAULT_REACT_DESCRIPTION.to_owned(),
            strategy: LoopStrategy::ReAct,
            system_prompt: None,
            allowed_tools: None,
        }
    }
}
