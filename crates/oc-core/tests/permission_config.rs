//! WP-5 权限配置测试：种子、模式预设、作用域规则与配置解析。

mod common;

use std::sync::Arc;

use oc_core::RuntimeConfig;
use oc_core::config_system::{
    ConfigFilter, ConfigScopeType, ConfigService, ConfigWrite, DefaultConfigValidator,
    EffectiveScope, KEY_PERMISSION_MODE, KEY_PERMISSION_RULES,
};
use oc_core::harness::policy::{
    PermissionMode, PermissionPolicyEvaluator, PermissionRuleConfig, PermissionScopeConfig,
    PermissionSettings, PermissionSubjectConfig, PolicyAction, PolicyEvaluator, PolicyInput,
    PolicyScope,
};
use oc_core::harness::settings::HarnessSettings;
use oc_protocol::ApprovalRisk;
use serde_json::json;

fn input(tool: &str, scope: PolicyScope) -> PolicyInput {
    PolicyInput::new(
        tool,
        ApprovalRisk::Medium,
        json!({"path": "notes/a.txt", "program": "git", "args": ["status"]}),
        std::env::temp_dir(),
        scope,
    )
}

fn settings(mode: PermissionMode, rules: Vec<PermissionRuleConfig>) -> Arc<HarnessSettings> {
    Arc::new(HarnessSettings {
        permission: PermissionSettings {
            mode,
            rules,
            ..PermissionSettings::default()
        },
        ..HarnessSettings::default()
    })
}

#[test]
fn permission_modes_apply_expected_defaults() {
    let scope = PolicyScope::default();
    let write = input("write_file", scope.clone());
    let default = PermissionPolicyEvaluator::new(settings(PermissionMode::Default, vec![]));
    assert_eq!(default.evaluate(&write).action, PolicyAction::Ask);
    let accept = PermissionPolicyEvaluator::new(settings(PermissionMode::AcceptEdits, vec![]));
    assert_eq!(accept.evaluate(&write).action, PolicyAction::Allow);
    let plan = PermissionPolicyEvaluator::new(settings(PermissionMode::Plan, vec![]));
    assert_eq!(plan.evaluate(&write).action, PolicyAction::Deny);
    let bypass = PermissionPolicyEvaluator::new(settings(PermissionMode::Bypass, vec![]));
    assert_eq!(bypass.evaluate(&write).action, PolicyAction::Allow);
}

#[test]
fn scoped_configured_rules_override_and_bypass_respects_deny() {
    let deny_rule = PermissionRuleConfig {
        id: "design-deny-read".to_owned(),
        subject: PermissionSubjectConfig::Tool {
            tool: "read_file".to_owned(),
        },
        scope: PermissionScopeConfig {
            mode: Some("design".to_owned()),
            ..PermissionScopeConfig::default()
        },
        effect: PolicyAction::Deny,
        priority: 10,
        reason: Some("设计模式禁止读取".to_owned()),
        approval_ttl_ms: None,
    };
    let design = PolicyScope {
        mode: Some("design".to_owned()),
        ..PolicyScope::default()
    };
    let code = PolicyScope {
        mode: Some("code".to_owned()),
        ..PolicyScope::default()
    };
    let evaluator =
        PermissionPolicyEvaluator::new(settings(PermissionMode::Default, vec![deny_rule.clone()]));
    assert_eq!(
        evaluator.evaluate(&input("read_file", design)).action,
        PolicyAction::Deny
    );
    assert_eq!(
        evaluator.evaluate(&input("read_file", code)).action,
        PolicyAction::Allow
    );
    let bypass = PermissionPolicyEvaluator::new(settings(PermissionMode::Bypass, vec![deny_rule]));
    assert_eq!(
        bypass
            .evaluate(&input(
                "read_file",
                PolicyScope {
                    mode: Some("design".to_owned()),
                    ..PolicyScope::default()
                }
            ))
            .action,
        PolicyAction::Deny
    );
}

#[tokio::test]
async fn permission_seeds_and_runtime_config_resolve_scoped_rules() {
    let repositories = common::in_memory_repositories().await;
    let config = ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    );
    let definitions = config
        .list_definitions(ConfigFilter {
            category: Some("permission".to_owned()),
            tag: None,
        })
        .await
        .expect("读取权限配置定义");
    assert_eq!(definitions.len(), 3);
    config
        .set(ConfigWrite {
            config_key: KEY_PERMISSION_MODE.to_owned(),
            scope_type: ConfigScopeType::Mode,
            scope_id: "design".to_owned(),
            value: json!("bogus"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect_err("enum 值需符合 allowed_values");
    config
        .set(ConfigWrite {
            config_key: KEY_PERMISSION_MODE.to_owned(),
            scope_type: ConfigScopeType::Mode,
            scope_id: "design".to_owned(),
            value: json!("plan"),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入模式级权限模式");
    config
        .set(ConfigWrite {
            config_key: KEY_PERMISSION_RULES.to_owned(),
            scope_type: ConfigScopeType::Mode,
            scope_id: "design".to_owned(),
            value: json!([{
                "id": "allow-read",
                "subject": {"type": "tool", "tool": "read_file"},
                "effect": "allow",
                "priority": 5
            }]),
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .expect("写入模式级权限规则");
    let resolved = RuntimeConfig::resolve(
        &config,
        &EffectiveScope {
            mode: Some("design".to_owned()),
            ..EffectiveScope::default()
        },
    )
    .await
    .expect("解析运行时配置");
    assert_eq!(resolved.settings.permission.mode, PermissionMode::Plan);
    assert_eq!(resolved.settings.permission.rules.len(), 1);
}
