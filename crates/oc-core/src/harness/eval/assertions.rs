//! 声明式断言评估：基于 turn 结果、事件流、工具调用、账本与工作区文件。

use std::path::Path;

use oc_protocol::{Event, EventKind, TurnResultStatus, TurnStartResult};

use crate::constants::event_payload;
use crate::domain::models::ModelCallRecord;
use crate::harness::error::HarnessError;

use super::types::{EvalScenario, validate_workspace_relative_path};

/// 断言输入：一次场景运行的事实集合。
pub struct AssertionInput<'a> {
    /// 场景定义。
    pub scenario: &'a EvalScenario,
    /// 场景工作区目录。
    pub workspace: &'a Path,
    /// turn 执行结果。
    pub outcome: Result<&'a TurnStartResult, &'a HarnessError>,
    /// 会话事件流（按序号升序）。
    pub events: &'a [Event],
    /// 模型调用账本记录。
    pub model_calls: &'a [ModelCallRecord],
    /// 工具调用次数（`ToolCallStarted` 事件计数）。
    pub tool_calls: u32,
}

/// 评估全部声明式断言；返回人类可读的失败原因列表（为空表示通过）。
pub fn evaluate_assertions(input: &AssertionInput<'_>) -> Vec<String> {
    let result = match input.outcome {
        Ok(result) => result,
        Err(error) => return vec![format!("turn 执行失败：{error}")],
    };
    if result.status != TurnResultStatus::Completed {
        return vec![format!("turn 未正常完成：{:?}", result.status)];
    }
    let mut failures = Vec::new();
    check_response(input.scenario, result, &mut failures);
    check_files(input.scenario, input.workspace, &mut failures);
    check_tools(input.scenario, input.events, &mut failures);
    check_events(input.scenario, input.events, &mut failures);
    check_budgets(input, &mut failures);
    failures
}

fn check_response(scenario: &EvalScenario, result: &TurnStartResult, failures: &mut Vec<String>) {
    for needle in &scenario.assertions.final_response_contains {
        if !result.final_response.contains(needle) {
            failures.push(format!("最终回复缺少片段：{needle}"));
        }
    }
}

fn check_files(scenario: &EvalScenario, workspace: &Path, failures: &mut Vec<String>) {
    for expected in &scenario.assertions.expected_files {
        if let Err(error) = validate_workspace_relative_path(&expected.path) {
            failures.push(error.to_string());
            continue;
        }
        let content = match std::fs::read_to_string(workspace.join(&expected.path)) {
            Ok(content) => content,
            Err(_) => {
                failures.push(format!("缺少期望文件：{}", expected.path));
                continue;
            }
        };
        if let Some(snippet) = &expected.contains
            && !content.contains(snippet)
        {
            failures.push(format!("文件 {} 缺少期望内容：{snippet}", expected.path));
        }
    }
}

fn check_tools(scenario: &EvalScenario, events: &[Event], failures: &mut Vec<String>) {
    let called: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == EventKind::ToolCallStarted)
        .filter_map(|event| {
            event
                .payload
                .get(event_payload::TOOL_NAME)
                .and_then(|value| value.as_str())
        })
        .collect();
    for required in &scenario.assertions.required_tools {
        if !called.contains(&required.as_str()) {
            failures.push(format!("未调用必需工具：{required}"));
        }
    }
    for forbidden in &scenario.assertions.forbidden_tools {
        if called.contains(&forbidden.as_str()) {
            failures.push(format!("调用了禁止工具：{forbidden}"));
        }
    }
}

fn check_events(scenario: &EvalScenario, events: &[Event], failures: &mut Vec<String>) {
    for required in &scenario.assertions.required_events {
        if !events
            .iter()
            .any(|event| event_label(event.kind) == required.as_str())
        {
            failures.push(format!("缺少必需事件：{required}"));
        }
    }
}

fn event_label(kind: EventKind) -> String {
    serde_json::to_value(kind)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

fn check_budgets(input: &AssertionInput<'_>, failures: &mut Vec<String>) {
    let assertions = &input.scenario.assertions;
    let model_calls = u32::try_from(input.model_calls.len()).unwrap_or(u32::MAX);
    if let Some(max) = assertions.max_model_calls
        && model_calls > max
    {
        failures.push(format!("模型调用次数超限：{model_calls} > {max}"));
    }
    if let Some(max) = assertions.max_tool_calls
        && input.tool_calls > max
    {
        failures.push(format!("工具调用次数超限：{} > {max}", input.tool_calls));
    }
    let cost_micros: u64 = input
        .model_calls
        .iter()
        .map(|record| record.total_cost_micros)
        .sum();
    if let Some(max) = assertions.max_cost_micros
        && cost_micros > max
    {
        failures.push(format!("成本超限：{cost_micros} > {max} micro-USD"));
    }
}
