//! 性质测试：AgentRun 状态机、策略优先级与上下文预算公式。

use oc_agent::{AgentRun, AgentRunConfig, AgentRunError, RunPhase, ToolResult};
use oc_core::harness::{
    ContextBudgetInput, ContextBudgetPlanner, DefaultContextBudgetPlanner, PolicyAction,
    PolicyEvaluator, PolicyInput, PolicyRule, PolicyScope, RulePolicyEvaluator,
    default_capabilities,
};
use oc_protocol::{AgentRunStep, ApprovalRisk, ToolTicket};
use proptest::prelude::*;

const RUN_ID: &str = "run-prop";
const SESSION_ID: &str = "session-prop";
const TURN_ID: &str = "turn-prop";
const TOOL_NAME: &str = "echo_tool";

fn run(max_model_calls: u32) -> AgentRun {
    AgentRun::new(AgentRunConfig::new(
        RUN_ID,
        SESSION_ID,
        TURN_ID,
        max_model_calls,
    ))
}

fn ticket(index: usize) -> ToolTicket {
    ToolTicket {
        id: format!("ticket-{index}"),
        run_id: RUN_ID.to_owned(),
        call_index: u32::try_from(index).expect("索引可转换"),
        tool_name: TOOL_NAME.to_owned(),
        arguments_digest: "digest".to_owned(),
        issued_at_ms: 0,
    }
}

fn action(code: u8) -> PolicyAction {
    match code % 3 {
        0 => PolicyAction::Allow,
        1 => PolicyAction::Ask,
        _ => PolicyAction::Deny,
    }
}

proptest! {
    #[test]
    fn agent_run_enforces_model_call_budget(max_calls in 1u32..=10) {
        let mut run = run(max_calls);
        let mut calls = 0u32;
        loop {
            match run.next_step() {
                Ok(AgentRunStep::CallModel { step }) => {
                    calls = calls.saturating_add(1);
                    prop_assert_eq!(step, calls);
                    run.record_model_response(vec![ticket(0)], None)
                        .expect("合法 ticket 应被接受");
                    let Ok(AgentRunStep::CallTools { tickets }) = run.next_step() else {
                        panic!("ToolsReady 之后应返回 CallTools");
                    };
                    prop_assert_eq!(tickets.len(), 1);
                    run.record_tool_result(ToolResult {
                        ticket_id: tickets[0].id.clone(),
                        output: "ok".to_owned(),
                        is_error: false,
                    })
                    .expect("待处理 ticket 结果应被接受");
                }
                Err(AgentRunError::StepBudgetExhausted { max_model_calls }) => {
                    prop_assert_eq!(max_model_calls, max_calls);
                    prop_assert_eq!(calls, max_calls);
                    let failed = matches!(run.phase(), RunPhase::Failed { .. });
                    prop_assert!(failed);
                    break;
                }
                other => panic!("非预期状态机步骤：{other:?}"),
            }
        }
    }

    #[test]
    fn duplicate_tickets_are_rejected_without_phase_mutation(count in 2usize..=4) {
        let mut run = run(2);
        let Ok(AgentRunStep::CallModel { .. }) = run.next_step() else {
            panic!("初始状态应发起模型调用");
        };
        let before = run.phase().clone();
        let tickets = vec![ticket(0); count];
        let error = run
            .record_model_response(tickets, None)
            .expect_err("重复 ticket 必须拒绝");
        prop_assert!(matches!(error, AgentRunError::DuplicateTicket(_)));
        prop_assert_eq!(run.phase(), &before);
    }

    #[test]
    fn agent_run_json_roundtrip_is_lossless(ops in prop::collection::vec(0u8..5, 0..24)) {
        let mut run = run(8);
        for op in ops {
            match op {
                0 | 3 => {
                    let _ = run.next_step();
                }
                1 => {
                    if matches!(run.phase(), RunPhase::AwaitingModel { .. }) {
                        let _ = run.record_model_response(Vec::new(), Some("done".to_owned()));
                    }
                }
                2 => {
                    if matches!(run.phase(), RunPhase::AwaitingModel { .. }) {
                        let _ = run.record_model_response(vec![ticket(0)], None);
                    }
                }
                _ => {
                    if let RunPhase::AwaitingToolResults { pending } = run.phase().clone()
                        && let Some(ticket_id) = pending.first()
                    {
                        let _ = run.record_tool_result(ToolResult {
                            ticket_id: ticket_id.clone(),
                            output: "ok".to_owned(),
                            is_error: false,
                        });
                    }
                }
            }
            let json = serde_json::to_string(&run).expect("序列化 AgentRun");
            let restored: AgentRun = serde_json::from_str(&json).expect("反序列化 AgentRun");
            prop_assert_eq!(&restored, &run);
        }
    }

    #[test]
    fn rule_priority_dominates_and_ties_pick_more_severe_action(
        first_priority in -3i32..=3,
        second_priority in -3i32..=3,
        first_code in 0u8..3,
        second_code in 0u8..3,
    ) {
        let first_effect = action(first_code);
        let second_effect = action(second_code);
        let first = PolicyRule::tool("first", TOOL_NAME, first_effect, "first rule")
            .with_priority(first_priority);
        let second = PolicyRule::tool("second", TOOL_NAME, second_effect, "second rule")
            .with_priority(second_priority);
        let evaluator = RulePolicyEvaluator::new(vec![first, second]);
        let input = PolicyInput::new(
            TOOL_NAME,
            ApprovalRisk::Low,
            serde_json::json!({}),
            std::path::PathBuf::from("."),
            PolicyScope::default(),
        );
        let decision = evaluator.evaluate(&input);
        let expected = if first_priority > second_priority {
            first_effect
        } else if second_priority > first_priority {
            second_effect
        } else if first_effect.severity() >= second_effect.severity() {
            first_effect
        } else {
            second_effect
        };
        prop_assert_eq!(decision.action, expected);
    }

    #[test]
    fn budget_planner_matches_window_reserve_and_threshold_formula(
        window in 1_000u64..50_000,
        reserve in 0u64..50_000,
        estimated in 0u64..80_000,
    ) {
        let capabilities = default_capabilities("gpt-4o-mini");
        let plan = DefaultContextBudgetPlanner.plan(ContextBudgetInput {
            capabilities: &capabilities,
            configured_context_window_tokens: window,
            configured_reserve_tokens: reserve,
            estimated_tokens: estimated,
        });
        let effective_window = window.min(capabilities.context_window);
        let effective_reserve = reserve.min(effective_window);
        let expected_limit = effective_window - effective_reserve;
        prop_assert_eq!(plan.context_window_tokens, effective_window);
        prop_assert_eq!(plan.reserve_tokens, effective_reserve);
        prop_assert_eq!(plan.input_limit_tokens, expected_limit);
        prop_assert_eq!(plan.should_compact, estimated >= expected_limit);
        prop_assert_eq!(plan.remaining_tokens, expected_limit.saturating_sub(estimated));
    }
}
