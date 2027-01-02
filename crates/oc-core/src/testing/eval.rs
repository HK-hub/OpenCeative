//! 白盒测试：百分位/汇总、cassette 路径规范化、场景校验与断言规则。

use std::collections::BTreeMap;

use oc_protocol::{Event, EventKind, TurnResultStatus, TurnStartResult};
use serde_json::json;

use crate::constants::event_payload;
use crate::domain::models::{ModelCallKind, ModelCallRecord};
use crate::harness::eval::{
    AssertionInput, EvalAssertions, EvalError, EvalScenario, EvalScenarioResult,
    EvalSettingsOverride, EvalSloThresholds, EvalTrialSummary, EvalTrials, ExpectedFile,
    evaluate_assertions, percentile_ms, summarize, validate_scenario_id,
    validate_workspace_relative_path,
};
use crate::harness::provider::{
    CassetteRequestCanonicalizer, ChatMessage, ChatRequest, CostSource, DATE_PLACEHOLDER,
    IdentityCanonicalizer, PLATFORM_PLACEHOLDER, PathSubstitutionCanonicalizer, PromptCachePlan,
    SHELL_PLACEHOLDER, WORKSPACE_PLACEHOLDER,
};
use crate::harness::settings::HarnessSettings;

fn scenario(assertions: EvalAssertions) -> EvalScenario {
    EvalScenario {
        id: "sample".to_owned(),
        name: "示例场景".to_owned(),
        description: String::new(),
        prompt: "请回答".to_owned(),
        model: None,
        settings: EvalSettingsOverride::default(),
        cassette: "sample".to_owned(),
        workspace_files: BTreeMap::new(),
        assertions,
        trials: EvalTrials::default(),
    }
}

fn scenario_result(
    id: &str,
    passed: bool,
    latency_ms: u64,
    input_tokens: u64,
) -> EvalScenarioResult {
    EvalScenarioResult {
        scenario_id: id.to_owned(),
        name: id.to_owned(),
        passed,
        failures: if passed {
            Vec::new()
        } else {
            vec!["失败".to_owned()]
        },
        model_calls: 1,
        tool_calls: 2,
        input_tokens,
        output_tokens: 3,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        cost_micros: 10,
        latency_ms,
        trial_summary: EvalTrialSummary {
            trials: 1,
            passed: u32::from(passed),
            pass_at_k: None,
            judge: None,
        },
    }
}

fn model_call(cost_micros: u64) -> ModelCallRecord {
    ModelCallRecord {
        id: "call-1".to_owned(),
        project_id: "project".to_owned(),
        session_id: "session".to_owned(),
        run_id: Some("run".to_owned()),
        turn_id: Some("turn".to_owned()),
        kind: ModelCallKind::Conversation,
        provider: "mock".to_owned(),
        model: "gpt-4o-mini".to_owned(),
        input_tokens: 10,
        output_tokens: 2,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        input_cost_micros: cost_micros,
        output_cost_micros: 0,
        total_cost_micros: cost_micros,
        cost_source: CostSource::UnknownModel,
        latency_ms: 5,
        created_at_ms: 0,
    }
}

fn tool_event(seq: u64, tool_name: &str) -> Event {
    Event {
        seq,
        session_id: "session".to_owned(),
        kind: EventKind::ToolCallStarted,
        payload: json!({ event_payload::TOOL_NAME: tool_name }),
        created_at_ms: 0,
    }
}

fn completed_turn(final_response: &str) -> TurnStartResult {
    TurnStartResult {
        run_id: "run".to_owned(),
        turn_id: "turn".to_owned(),
        status: TurnResultStatus::Completed,
        final_response: final_response.to_owned(),
        model_calls: 1,
    }
}

#[test]
fn percentile_uses_nearest_rank_and_handles_empty_input() {
    let values = [10, 20, 30, 40, 50];
    assert_eq!(percentile_ms(&values, 50), 30);
    assert_eq!(percentile_ms(&values, 95), 50);
    assert_eq!(percentile_ms(&values, 100), 50);
    assert_eq!(percentile_ms(&values, 0), 0);
    assert_eq!(percentile_ms(&[], 50), 0);
    assert_eq!(percentile_ms(&[7], 95), 7);
}

#[test]
fn summarize_aggregates_success_rate_tokens_cost_and_latency() {
    let report = summarize(
        "suite",
        vec![
            scenario_result("a", true, 10, 100),
            scenario_result("b", false, 30, 50),
        ],
    );
    assert_eq!(report.suite, "suite");
    assert_eq!(report.summary.total, 2);
    assert_eq!(report.summary.passed, 1);
    assert_eq!(report.summary.failed, 1);
    assert!((report.summary.success_rate - 0.5).abs() < f64::EPSILON);
    assert_eq!(report.summary.total_model_calls, 2);
    assert_eq!(report.summary.total_tool_calls, 4);
    assert_eq!(report.summary.total_input_tokens, 150);
    assert_eq!(report.summary.total_output_tokens, 6);
    assert_eq!(report.summary.total_cost_micros, 20);
    assert_eq!(report.summary.latency_p50_ms, 10);
    assert_eq!(report.summary.latency_p95_ms, 30);

    let empty = summarize("empty", Vec::new());
    assert_eq!(empty.summary.total, 0);
    assert_eq!(empty.summary.success_rate, 0.0);
    assert_eq!(empty.summary.latency_p50_ms, 0);
}

#[test]
fn path_substitution_canonicalizer_normalizes_both_separators() {
    let request = ChatRequest {
        model: "gpt-4o-mini".to_owned(),
        messages: vec![
            ChatMessage::system(
                r"工作区 C:\work\eval-1 与 C:/work/eval-1；当前 UTC 日期：2026-12-30；Today's date is 2026-12-30",
            ),
            ChatMessage::user("保持原样"),
        ],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: Some(PromptCachePlan {
            key: Some("path-dependent-hash".to_owned()),
            stable_prefix: true,
        }),
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let canonicalizer = PathSubstitutionCanonicalizer::new(r"C:\work\eval-1\");
    let normalized = canonicalizer.canonicalize(request.clone());
    let expected = format!(
        "工作区 {WORKSPACE_PLACEHOLDER} 与 {WORKSPACE_PLACEHOLDER}；当前 UTC 日期：{DATE_PLACEHOLDER}；Today's date is {DATE_PLACEHOLDER}"
    );
    assert_eq!(
        normalized.messages[0].text().as_deref(),
        Some(expected.as_str())
    );
    assert_eq!(normalized.messages[1].text().as_deref(), Some("保持原样"));
    let plan = normalized.prompt_cache.expect("保留 prompt cache 计划");
    assert_eq!(plan.key, None, "路径相关哈希键应被清除");
    assert!(plan.stable_prefix);

    let identity = IdentityCanonicalizer.canonicalize(request.clone());
    assert_eq!(identity, request);
}

#[test]
fn path_substitution_canonicalizer_normalizes_platform_shell_and_line_endings() {
    let request = ChatRequest {
        model: "gpt-4o-mini".to_owned(),
        messages: vec![ChatMessage::system(
            "# 当前运行环境\r\n- 操作系统：windows\r\n- 终端 shell：powershell\r\n- 当前 UTC 日期：2026-12-30\r\n平台：macos",
        )],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let canonicalizer = PathSubstitutionCanonicalizer::new("/tmp/eval");
    let normalized = canonicalizer.canonicalize(request);
    let expected = format!(
        "# 当前运行环境\n- 操作系统：{PLATFORM_PLACEHOLDER}\n- 终端 shell：{SHELL_PLACEHOLDER}\n- 当前 UTC 日期：{DATE_PLACEHOLDER}\n平台：{PLATFORM_PLACEHOLDER}"
    );
    assert_eq!(
        normalized.messages[0].text().as_deref(),
        Some(expected.as_str())
    );
}

#[test]
fn scenario_validation_rejects_bad_id_and_escaping_paths() {
    assert!(validate_scenario_id("valid_id-1").is_ok());
    assert!(validate_scenario_id("../evil").is_err());
    assert!(validate_scenario_id("").is_err());
    assert!(validate_scenario_id(&"a".repeat(65)).is_err());

    assert!(validate_workspace_relative_path("notes/result.txt").is_ok());
    assert!(validate_workspace_relative_path("../escape.txt").is_err());
    assert!(validate_workspace_relative_path("a/../../b").is_err());
    assert!(validate_workspace_relative_path("/etc/passwd").is_err());
    assert!(validate_workspace_relative_path("").is_err());

    let mut invalid = scenario(EvalAssertions::default());
    invalid.id = "../escape".to_owned();
    assert!(matches!(
        invalid.validate(),
        Err(EvalError::InvalidScenario(_))
    ));
    invalid.id = "ok".to_owned();
    invalid.cassette = "../bad".to_owned();
    assert!(invalid.validate().is_err());
}

#[test]
fn settings_override_applies_and_validates_ranges() {
    let mut scenario = scenario(EvalAssertions::default());
    scenario.model = Some("custom-model".to_owned());
    scenario.settings = EvalSettingsOverride {
        auto_compact: Some(true),
        context_window_tokens: Some(1_200),
        reserve_tokens: Some(100),
        keep_recent_tokens: Some(80),
        max_compaction_input_chars: Some(4_000),
    };
    let mut settings = HarnessSettings::default();
    scenario.apply_settings(&mut settings).expect("覆盖应合法");
    assert_eq!(settings.default_model, "custom-model");
    assert!(settings.auto_compact);
    assert_eq!(settings.context_window_tokens, 1_200);
    assert_eq!(settings.keep_recent_tokens, 80);
    assert_eq!(settings.max_compaction_input_chars, 4_000);

    let minimal = scenario.clone();
    let mut minimal_settings = HarnessSettings::default();
    minimal
        .apply_settings(&mut minimal_settings)
        .expect("最小覆盖应合法");

    let mut invalid = scenario;
    invalid.settings.keep_recent_tokens = Some(0);
    let mut defaults = HarnessSettings::default();
    assert!(matches!(
        invalid.apply_settings(&mut defaults),
        Err(EvalError::Settings(_))
    ));
}

#[test]
fn assertions_report_missing_and_forbidden_observations() {
    let mut scenario = scenario(EvalAssertions {
        final_response_contains: vec!["完成".to_owned()],
        expected_files: vec![ExpectedFile {
            path: "../outside.txt".to_owned(),
            contains: None,
        }],
        required_tools: vec!["read_file".to_owned()],
        forbidden_tools: vec!["write_file".to_owned()],
        required_events: vec!["context_compacted".to_owned()],
        max_model_calls: Some(1),
        max_tool_calls: Some(1),
        max_cost_micros: Some(15),
    });
    scenario.prompt = "hi".to_owned();
    let turn = completed_turn("部分结果");
    let events = vec![
        tool_event(1, "write_file"),
        Event {
            seq: 2,
            session_id: "session".to_owned(),
            kind: EventKind::ContextCompacted,
            payload: json!({}),
            created_at_ms: 0,
        },
    ];
    let model_calls = vec![model_call(10), model_call(10)];
    let failures = evaluate_assertions(&AssertionInput {
        scenario: &scenario,
        workspace: std::path::Path::new("/nonexistent-eval-workspace"),
        outcome: Ok(&turn),
        events: &events,
        model_calls: &model_calls,
        tool_calls: 2,
    });
    let joined = failures.join("\n");
    assert!(joined.contains("最终回复缺少片段"));
    assert!(joined.contains("工作区路径"));
    assert!(joined.contains("未调用必需工具：read_file"));
    assert!(joined.contains("调用了禁止工具：write_file"));
    assert!(joined.contains("模型调用次数超限"));
    assert!(joined.contains("工具调用次数超限"));
    assert!(joined.contains("成本超限"));
    assert!(
        !joined.contains("缺少必需事件"),
        "已出现 context_compacted 时不应报缺少事件"
    );
}

#[test]
fn slo_thresholds_validate_parse_and_report_violations() {
    let thresholds = EvalSloThresholds::from_json(
        r#"{
            "min_success_rate": 1.0,
            "max_cost_micros": 100,
            "max_latency_p95_ms": 50,
            "max_model_calls": 3,
            "max_tool_calls": 4
        }"#,
    )
    .expect("合法阈值");
    let report = summarize(
        "suite",
        vec![
            scenario_result("a", true, 10, 100),
            scenario_result("b", false, 30, 50),
        ],
    );
    let violations = thresholds.evaluate(&report);
    assert_eq!(violations.len(), 1, "仅成功率违反：{violations:?}");
    assert!(violations[0].contains("成功率"));

    let strict = EvalSloThresholds::from_json(
        r#"{
            "min_success_rate": 1.0,
            "max_cost_micros": 10,
            "max_latency_p95_ms": 20,
            "max_model_calls": 1,
            "max_tool_calls": 1
        }"#,
    )
    .expect("合法阈值");
    let violations = strict.evaluate(&report);
    assert_eq!(violations.len(), 5, "全部指标应违反：{violations:?}");
    let joined = violations.join("\n");
    assert!(joined.contains("成功率"));
    assert!(joined.contains("成本"));
    assert!(joined.contains("延迟 p95"));
    assert!(joined.contains("模型调用"));
    assert!(joined.contains("工具调用"));

    assert!(matches!(
        EvalSloThresholds::from_json(
            r#"{"min_success_rate": 1.5, "max_cost_micros": 1, "max_latency_p95_ms": 1, "max_model_calls": 1, "max_tool_calls": 1}"#
        ),
        Err(EvalError::Slo(_))
    ));
    assert!(matches!(
        EvalSloThresholds::from_json(
            r#"{"min_success_rate": 1.0, "max_cost_micros": 1, "max_latency_p95_ms": 1, "max_model_calls": 1, "max_tool_calls": 1, "unknown": 1}"#
        ),
        Err(EvalError::Slo(_))
    ));
    assert!(matches!(
        EvalSloThresholds::from_json("not json"),
        Err(EvalError::Slo(_))
    ));
}
