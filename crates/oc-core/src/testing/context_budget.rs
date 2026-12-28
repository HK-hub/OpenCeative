//! 上下文预算规划白盒测试：模型窗口、用户窗口与输出预留取交集。

use crate::harness::context::{
    ContextBudgetInput, ContextBudgetPlanner, DefaultContextBudgetPlanner,
};
use crate::harness::provider::ModelCapabilities;

#[test]
fn planner_uses_smaller_window_and_preserves_output_reserve() {
    let capabilities = ModelCapabilities {
        context_window: 200_000,
        ..ModelCapabilities::default()
    };
    let plan = DefaultContextBudgetPlanner.plan(ContextBudgetInput {
        capabilities: &capabilities,
        configured_context_window_tokens: 128_000,
        configured_reserve_tokens: 16_000,
        estimated_tokens: 100_000,
    });
    assert_eq!(plan.context_window_tokens, 128_000);
    assert_eq!(plan.reserve_tokens, 16_000);
    assert_eq!(plan.input_limit_tokens, 112_000);
    assert_eq!(plan.remaining_tokens, 12_000);
    assert!(!plan.should_compact);
}

#[test]
fn planner_compacts_when_model_window_is_smaller_than_configuration() {
    let capabilities = ModelCapabilities {
        context_window: 64_000,
        ..ModelCapabilities::default()
    };
    let plan = DefaultContextBudgetPlanner.plan(ContextBudgetInput {
        capabilities: &capabilities,
        configured_context_window_tokens: 128_000,
        configured_reserve_tokens: 16_000,
        estimated_tokens: 50_000,
    });
    assert_eq!(plan.context_window_tokens, 64_000);
    assert_eq!(plan.input_limit_tokens, 48_000);
    assert_eq!(plan.remaining_tokens, 0);
    assert!(plan.should_compact);
}

#[test]
fn planner_never_returns_negative_remaining_budget() {
    let capabilities = ModelCapabilities {
        context_window: 1_000,
        ..ModelCapabilities::default()
    };
    let plan = DefaultContextBudgetPlanner.plan(ContextBudgetInput {
        capabilities: &capabilities,
        configured_context_window_tokens: 1_000,
        configured_reserve_tokens: 2_000,
        estimated_tokens: 10,
    });
    assert_eq!(plan.input_limit_tokens, 0);
    assert_eq!(plan.remaining_tokens, 0);
    assert!(plan.should_compact);
}
