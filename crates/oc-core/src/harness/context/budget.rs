//! 上下文预算规划：模型能力、用户窗口与输出预留的统一计算。

use crate::harness::provider::ModelCapabilities;

/// 预算规划输入。
pub struct ContextBudgetInput<'a> {
    /// 模型能力声明。
    pub capabilities: &'a ModelCapabilities,
    /// 用户配置的上下文窗口。
    pub configured_context_window_tokens: u64,
    /// 用户配置的输出预留 token。
    pub configured_reserve_tokens: u64,
    /// 当前上下文的估算或精确输入 token。
    pub estimated_tokens: u64,
}

/// 预算规划结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContextBudgetPlan {
    /// 实际生效的上下文窗口（用户配置与模型能力的较小值）。
    pub context_window_tokens: u64,
    /// 实际输出预留 token。
    pub reserve_tokens: u64,
    /// 压缩/溢出判断使用的输入上限。
    pub input_limit_tokens: u64,
    /// 当前估算输入 token。
    pub estimated_tokens: u64,
    /// 距离输入上限的剩余 token。
    pub remaining_tokens: u64,
    /// 是否应触发压缩。
    pub should_compact: bool,
}

/// 上下文预算规划端口。
pub trait ContextBudgetPlanner: Send + Sync {
    /// 按模型能力与配置计算预算计划。
    fn plan(&self, input: ContextBudgetInput<'_>) -> ContextBudgetPlan;
}

/// 默认预算规划器：窗口取配置与模型能力的较小值，预留不吞噬整个窗口。
#[derive(Debug, Default, Clone, Copy)]
pub struct DefaultContextBudgetPlanner;

impl ContextBudgetPlanner for DefaultContextBudgetPlanner {
    fn plan(&self, input: ContextBudgetInput<'_>) -> ContextBudgetPlan {
        let context_window_tokens = input
            .configured_context_window_tokens
            .min(input.capabilities.context_window);
        let reserve_tokens = input.configured_reserve_tokens.min(context_window_tokens);
        let input_limit_tokens = context_window_tokens.saturating_sub(reserve_tokens);
        ContextBudgetPlan {
            context_window_tokens,
            reserve_tokens,
            input_limit_tokens,
            estimated_tokens: input.estimated_tokens,
            remaining_tokens: input_limit_tokens.saturating_sub(input.estimated_tokens),
            should_compact: input.estimated_tokens >= input_limit_tokens,
        }
    }
}
