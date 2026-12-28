//! Agent 循环策略：v1 只支持 ReAct（推理 → 行动 → 观察回灌）。

use serde::{Deserialize, Serialize};

const STRATEGY_REACT: &str = "react";

/// Agent 循环策略；新增策略必须同时提供独立实现与测试，不得复用旧分支模拟。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LoopStrategy {
    /// 标准 ReAct 循环：模型调用 → 工具调用 → 结果回灌。
    #[default]
    ReAct,
}

impl LoopStrategy {
    /// 稳定配置值。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ReAct => STRATEGY_REACT,
        }
    }

    /// 解析配置值。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            STRATEGY_REACT => Some(Self::ReAct),
            _ => None,
        }
    }
}
