//! 策略组件契约测试：默认规则、作用域优先级、护栏与义务合并。

use std::path::PathBuf;
use std::sync::Arc;

use oc_core::harness::execution::ExecutionEnvironmentKind;
use oc_core::harness::policy::{
    PolicyAction, PolicyEvaluator, PolicyInput, PolicyObligations, PolicyPipeline, PolicyRule,
    PolicyRuleScope, PolicyScope, PolicySubject, RulePolicyEvaluator, default_code_rules,
};
use oc_protocol::{ApprovalRisk, tools};
use serde_json::json;

fn evaluate(evaluator: &RulePolicyEvaluator, tool_name: &str, risk: ApprovalRisk) -> PolicyAction {
    evaluator
        .evaluate(&PolicyInput::new(
            tool_name,
            risk,
            json!({}),
            ".",
            PolicyScope::default(),
        ))
        .action
}

#[test]
fn default_code_policy_allows_reads_and_asks_for_mutations() {
    let engine = RulePolicyEvaluator::new(default_code_rules());
    assert_eq!(
        evaluate(&engine, tools::READ_FILE, ApprovalRisk::Low),
        PolicyAction::Allow
    );
    assert_eq!(
        evaluate(&engine, tools::WRITE_FILE, ApprovalRisk::Medium),
        PolicyAction::Ask
    );
    assert_eq!(
        evaluate(&engine, tools::RUN_COMMAND, ApprovalRisk::High),
        PolicyAction::Ask
    );
    assert_eq!(
        evaluate(&engine, "unknown_high_risk", ApprovalRisk::High),
        PolicyAction::Ask
    );
}

#[test]
fn explicit_rule_overrides_default_risk_fallback() {
    let engine = RulePolicyEvaluator::new(default_code_rules()).with_rule(
        PolicyRule::tool(
            "custom:deny_command",
            tools::RUN_COMMAND,
            PolicyAction::Deny,
            "测试覆盖默认规则",
        )
        .with_priority(10),
    );
    assert_eq!(
        evaluate(&engine, tools::RUN_COMMAND, ApprovalRisk::High),
        PolicyAction::Deny
    );
}

#[test]
fn scoped_and_prefix_rules_choose_most_specific_and_explain_match() {
    let rules = vec![
        PolicyRule::tool(
            "allow-write",
            tools::WRITE_FILE,
            PolicyAction::Allow,
            "全局允许写文件",
        ),
        PolicyRule {
            id: "deny-secrets".to_owned(),
            scope: PolicyRuleScope {
                project_id: Some("p1".to_owned()),
                ..PolicyRuleScope::default()
            },
            subject: PolicySubject::ToolPathPrefix {
                tool: tools::WRITE_FILE.to_owned(),
                prefix: ".env".to_owned(),
            },
            effect: PolicyAction::Deny,
            priority: 1,
            obligations: PolicyObligations::default(),
            reason: "禁止写入环境变量文件".to_owned(),
        },
    ];
    let evaluator = RulePolicyEvaluator::new(rules);
    let decision = evaluator.evaluate(&PolicyInput::new(
        tools::WRITE_FILE,
        ApprovalRisk::Medium,
        json!({"path": ".env.local", "content": "x"}),
        PathBuf::from("."),
        PolicyScope {
            project_id: Some("p1".to_owned()),
            ..PolicyScope::default()
        },
    ));
    assert_eq!(decision.action, PolicyAction::Deny);
    assert_eq!(decision.matched_rule.as_deref(), Some("deny-secrets"));
    assert!(decision.reason.contains("禁止写入"));
}

#[test]
fn pipeline_guardrails_and_obligations_are_applied() {
    let rules = Arc::new(RulePolicyEvaluator::new(vec![
        PolicyRule::tool(
            "ask-command",
            tools::RUN_COMMAND,
            PolicyAction::Ask,
            "命令需要审批",
        )
        .with_obligations(PolicyObligations {
            minimum_environment: Some(ExecutionEnvironmentKind::Sandboxed),
            single_use_approval: true,
            approval_ttl_ms: Some(60_000),
        }),
    ]));
    let pipeline = PolicyPipeline::builtin(rules);
    let allowed = pipeline.evaluate(&PolicyInput::new(
        tools::RUN_COMMAND,
        ApprovalRisk::High,
        json!({"program": "rustc", "args": ["--version"]}),
        PathBuf::from("."),
        PolicyScope::default(),
    ));
    assert_eq!(allowed.action, PolicyAction::Ask);
    assert_eq!(
        allowed.obligations.minimum_environment,
        Some(ExecutionEnvironmentKind::Sandboxed)
    );

    let denied = pipeline.evaluate(&PolicyInput::new(
        tools::WRITE_FILE,
        ApprovalRisk::Medium,
        json!({"path": "../escape.txt", "content": "x"}),
        PathBuf::from("."),
        PolicyScope::default(),
    ));
    assert_eq!(denied.action, PolicyAction::Deny);
    assert!(denied.reason.contains("越界"));

    let dangerous = pipeline.evaluate(&PolicyInput::new(
        tools::RUN_COMMAND,
        ApprovalRisk::High,
        json!({"program": "format", "args": ["C:"]}),
        PathBuf::from("."),
        PolicyScope::default(),
    ));
    assert_eq!(dangerous.action, PolicyAction::Deny);
    assert!(pipeline.guardrail_names().contains(&"dangerous_command"));
}

#[test]
fn dangerous_command_guardrail_scans_shell_command_strings() {
    let pipeline =
        PolicyPipeline::builtin(Arc::new(RulePolicyEvaluator::new(default_code_rules())));
    for command in [
        "rm -rf /",
        "sudo rm -r -f /*",
        "shutdown -h now",
        "cmd /c rmdir /s /q C:\\",
        "powershell -Command Remove-Item -Recurse C:\\",
        "dd if=/dev/zero of=/dev/sda",
    ] {
        let decision = pipeline.evaluate(&PolicyInput::new(
            tools::RUN_COMMAND,
            ApprovalRisk::High,
            json!({"command": command}),
            ".",
            PolicyScope::default(),
        ));
        assert_eq!(
            decision.action,
            PolicyAction::Deny,
            "command={command} decision={decision:?}"
        );
    }
    let safe = pipeline.evaluate(&PolicyInput::new(
        tools::RUN_COMMAND,
        ApprovalRisk::High,
        json!({"command": "git log --format=oneline -n 5"}),
        ".",
        PolicyScope::default(),
    ));
    assert_ne!(
        safe.action,
        PolicyAction::Deny,
        "正常命令不得被危险护栏误杀：{safe:?}"
    );
}
