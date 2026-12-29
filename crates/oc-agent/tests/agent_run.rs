//! 验证 AgentRun 正常循环、ticket 校验、预算、取消与序列化恢复。

use oc_agent::{
    AgentRun, AgentRunConfig, AgentRunError, AgentSettings, DEFAULT_MAX_MODEL_CALLS, RunPhase,
    ToolResult,
};
use oc_protocol::{AgentRunStep, ToolTicket};

fn config(max_model_calls: u32) -> AgentRunConfig {
    AgentRunConfig::new("run-1", "session-1", "turn-1", max_model_calls)
}

fn ticket(id: &str, run_id: &str) -> ToolTicket {
    ToolTicket {
        id: id.to_owned(),
        run_id: run_id.to_owned(),
        call_index: 0,
        tool_name: "read_file".to_owned(),
        arguments_digest: "sha256:example".to_owned(),
        issued_at_ms: 1_700_000_000_000,
    }
}

#[test]
fn completes_a_model_tool_model_loop_and_done_step() {
    let mut run = AgentRun::new(config(3));

    assert_eq!(
        run.next_step().expect("initial model step"),
        AgentRunStep::CallModel { step: 1 }
    );
    let tool_ticket = ticket("ticket-1", "run-1");
    run.record_model_response(vec![tool_ticket.clone()], None)
        .expect("model requests one tool");

    assert_eq!(
        run.next_step().expect("tool step"),
        AgentRunStep::CallTools {
            tickets: vec![tool_ticket.clone()]
        }
    );
    run.record_tool_result(ToolResult {
        ticket_id: tool_ticket.id,
        output: "file contents".to_owned(),
        is_error: false,
    })
    .expect("tool result is accepted");

    assert_eq!(
        run.next_step().expect("second model step"),
        AgentRunStep::CallModel { step: 2 }
    );
    run.record_model_response(Vec::new(), Some("finished".to_owned()))
        .expect("final answer completes run");

    assert_eq!(
        run.next_step().expect("done step"),
        AgentRunStep::Done {
            final_response: "finished".to_owned()
        }
    );
    assert_eq!(run.phase(), &RunPhase::Completed);
    assert_eq!(run.next_step(), Err(AgentRunError::AlreadyCompleted));
}

#[test]
fn rejects_wrong_run_duplicate_and_unknown_tickets() {
    let mut run = AgentRun::new(config(3));
    run.next_step().expect("model step");

    let error = run
        .record_model_response(vec![ticket("ticket-1", "other-run")], None)
        .expect_err("ticket from another run is rejected");
    assert!(matches!(error, AgentRunError::TicketRunMismatch { .. }));
    assert!(matches!(run.phase(), RunPhase::AwaitingModel { step: 1 }));

    run.record_model_response(
        vec![ticket("ticket-1", "run-1"), ticket("ticket-1", "run-1")],
        None,
    )
    .expect_err("duplicate ticket ids are rejected");
    assert!(matches!(run.phase(), RunPhase::AwaitingModel { step: 1 }));

    run.record_model_response(vec![ticket("ticket-1", "run-1")], None)
        .expect("valid ticket");
    run.next_step().expect("tool step");

    let error = run
        .record_tool_result(ToolResult {
            ticket_id: "unknown".to_owned(),
            output: String::new(),
            is_error: false,
        })
        .expect_err("unknown ticket result is rejected");
    assert_eq!(error, AgentRunError::UnknownTicket("unknown".to_owned()));
}

#[test]
fn fails_when_model_step_budget_is_exhausted() {
    let mut run = AgentRun::new(config(1));
    assert_eq!(
        run.next_step().expect("first model call"),
        AgentRunStep::CallModel { step: 1 }
    );
    run.record_model_response(vec![ticket("ticket-1", "run-1")], None)
        .expect("tool requested");
    run.next_step().expect("tool step");
    run.record_tool_result(ToolResult {
        ticket_id: "ticket-1".to_owned(),
        output: "ok".to_owned(),
        is_error: false,
    })
    .expect("tool completed");

    assert_eq!(
        run.next_step(),
        Err(AgentRunError::StepBudgetExhausted { max_model_calls: 1 })
    );
    assert!(matches!(run.phase(), RunPhase::Failed { .. }));
}

#[test]
fn cancellation_and_serialization_preserve_progress() {
    let mut run = AgentRun::new(config(3));
    run.next_step().expect("model step");
    run.record_model_response(vec![ticket("ticket-1", "run-1")], None)
        .expect("tool requested");

    let encoded = serde_json::to_string(&run).expect("run must serialize");
    let mut restored: AgentRun = serde_json::from_str(&encoded).expect("run must deserialize");
    assert_eq!(restored, run);
    assert!(matches!(restored.phase(), RunPhase::ToolsReady { .. }));

    let mut missing_field: serde_json::Value = serde_json::from_str(&encoded).expect("run json");
    missing_field
        .as_object_mut()
        .expect("run object")
        .remove("done_emitted");
    assert!(
        serde_json::from_value::<AgentRun>(missing_field).is_err(),
        "缺少内部状态字段的旧格式必须拒绝"
    );

    restored.cancel().expect("run can be cancelled");
    assert_eq!(restored.next_step(), Err(AgentRunError::Cancelled));
    assert_eq!(restored.phase(), &RunPhase::Cancelled);
}

#[test]
fn default_agent_settings_supply_a_validated_budget() {
    let settings = AgentSettings::default();
    assert_eq!(settings.max_model_calls, DEFAULT_MAX_MODEL_CALLS);

    let config = AgentRunConfig::from_settings("run-2", "session-2", "turn-2", &settings)
        .expect("default settings are valid");
    let mut run = AgentRun::new(config);
    assert_eq!(
        run.next_step().expect("first step uses configured budget"),
        AgentRunStep::CallModel { step: 1 }
    );

    let invalid = AgentSettings {
        max_model_calls: 0,
        ..AgentSettings::default()
    };
    assert!(AgentRunConfig::from_settings("run-3", "session-3", "turn-3", &invalid).is_err());
}

#[test]
fn stop_hook_feedback_reopens_completed_run_without_resetting_budget() {
    let mut run = AgentRun::new(config(2));
    run.next_step().expect("initial model step");
    run.record_model_response(Vec::new(), Some("第一版".to_owned()))
        .expect("first completion");
    assert_eq!(
        run.next_step().expect("first done"),
        AgentRunStep::Done {
            final_response: "第一版".to_owned()
        }
    );

    run.continue_after_stop_hook()
        .expect("reopen after stop hook");
    assert_eq!(run.phase(), &RunPhase::Ready);
    assert_eq!(run.model_calls(), 1);
    assert_eq!(
        run.next_step().expect("second model step"),
        AgentRunStep::CallModel { step: 2 }
    );
    run.record_model_response(Vec::new(), Some("第二版".to_owned()))
        .expect("second completion");
    assert_eq!(
        run.next_step().expect("second done"),
        AgentRunStep::Done {
            final_response: "第二版".to_owned()
        }
    );

    let mut fresh = AgentRun::new(config(2));
    assert!(matches!(
        fresh.continue_after_stop_hook(),
        Err(AgentRunError::InvalidTransition { .. })
    ));

    run.continue_after_stop_hook().expect("reopen again");
    assert_eq!(
        run.next_step(),
        Err(AgentRunError::StepBudgetExhausted { max_model_calls: 2 })
    );
    assert!(matches!(run.phase(), RunPhase::Failed { .. }));
}
