//! 子代理白盒测试：配置校验、内置类型/注册表、工具白名单裁剪与后台通知格式化。

use oc_protocol::tools as tool_names;

use std::sync::Arc;

use crate::harness::RecoverySettings;
use crate::harness::model_policy::{ModelExecutionPolicy, ModelSelectionSource};
use crate::harness::settings::HarnessSettings;
use crate::harness::subagent::{
    DEFAULT_SUBAGENT_MAX_CONCURRENT, DEFAULT_SUBAGENT_MAX_DEPTH, DEFAULT_SUBAGENT_MAX_MODEL_CALLS,
    DEFAULT_SUBAGENT_MAX_WAIT_MS, DEFAULT_SUBAGENT_TYPE, MAX_SUBAGENT_MAX_CONCURRENT,
    MAX_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_MAX_MODEL_CALLS, MAX_SUBAGENT_MAX_WAIT_MS,
    MIN_SUBAGENT_MAX_WAIT_MS, PROFILE_EXPLORE, PROFILE_PLAN, SubagentProfile, SubagentRegistry,
    SubagentSettings, SubagentSnapshot, SubagentStatus, SubagentWorktree, builtin_profiles,
    child_settings_provider, effective_allowed_tools, format_notification,
};

#[test]
fn child_settings_apply_policy_model_and_preserve_recovery_settings() {
    let base = HarnessSettings {
        default_model: "global-model".to_owned(),
        recovery: RecoverySettings {
            fallback_models: vec!["fallback-model".to_owned()],
            ..RecoverySettings::default()
        },
        ..HarnessSettings::default()
    };
    let profile = SubagentProfile {
        name: "explore".to_owned(),
        description: "test".to_owned(),
        prompt_template: "test".to_owned(),
        allowed_tools: None,
        model: None,
        max_model_calls: None,
    };
    let inherited_policy = ModelExecutionPolicy::inherited(
        "parent-current-model",
        Some("parent-current-model".to_owned()),
        true,
        true,
    )
    .expect("继承策略");
    let inherited = child_settings_provider(Arc::new(base.clone()), &profile, &inherited_policy);
    let snapshot = inherited.snapshot();
    assert_eq!(snapshot.default_model, "parent-current-model");
    assert!(snapshot.recovery.enabled);
    assert!(!snapshot.recovery.fallback_models.is_empty());

    let explicit_policy =
        ModelExecutionPolicy::explicit("cheap-model", ModelSelectionSource::Request)
            .expect("显式策略");
    let explicit = child_settings_provider(Arc::new(base), &profile, &explicit_policy);
    let snapshot = explicit.snapshot();
    assert_eq!(snapshot.default_model, "cheap-model");
    assert!(snapshot.recovery.enabled);
    assert!(!snapshot.recovery.fallback_models.is_empty());
}

#[test]
fn settings_defaults_and_validation_boundaries() {
    let defaults = SubagentSettings::default();
    assert!(defaults.enabled);
    assert_eq!(defaults.max_depth, DEFAULT_SUBAGENT_MAX_DEPTH);
    assert_eq!(defaults.max_concurrent, DEFAULT_SUBAGENT_MAX_CONCURRENT);
    assert_eq!(defaults.max_model_calls, DEFAULT_SUBAGENT_MAX_MODEL_CALLS);
    assert_eq!(defaults.max_wait_ms, DEFAULT_SUBAGENT_MAX_WAIT_MS);
    assert!(defaults.validate().is_ok());

    let cases = [
        SubagentSettings {
            max_depth: MAX_SUBAGENT_MAX_DEPTH + 1,
            ..defaults
        },
        SubagentSettings {
            max_concurrent: 0,
            ..defaults
        },
        SubagentSettings {
            max_concurrent: MAX_SUBAGENT_MAX_CONCURRENT + 1,
            ..defaults
        },
        SubagentSettings {
            max_model_calls: 0,
            ..defaults
        },
        SubagentSettings {
            max_model_calls: MAX_SUBAGENT_MAX_MODEL_CALLS + 1,
            ..defaults
        },
        SubagentSettings {
            max_wait_ms: MIN_SUBAGENT_MAX_WAIT_MS - 1,
            ..defaults
        },
        SubagentSettings {
            max_wait_ms: MAX_SUBAGENT_MAX_WAIT_MS + 1,
            ..defaults
        },
    ];
    for settings in cases {
        assert!(
            settings.validate().is_err(),
            "越界子代理配置必须校验失败：{settings:?}"
        );
    }
}

#[test]
fn builtin_registry_exposes_three_profiles_with_sorted_names() {
    let registry = SubagentRegistry::builtin();
    let names = registry.names();
    assert_eq!(
        names,
        vec![
            PROFILE_EXPLORE.to_owned(),
            DEFAULT_SUBAGENT_TYPE.to_owned(),
            PROFILE_PLAN.to_owned(),
        ],
        "内置类型应按名称排序"
    );
    assert_eq!(builtin_profiles().len(), 3);
    let infos = registry.infos();
    assert_eq!(infos.len(), 3);
    for info in infos {
        assert!(!info.description.trim().is_empty());
    }
}

#[test]
fn read_only_profiles_never_include_mutating_or_delegation_tools() {
    let registry = SubagentRegistry::builtin();
    for name in [PROFILE_EXPLORE, PROFILE_PLAN] {
        let profile = registry.get(name).expect("内置只读类型存在");
        let allowed = profile
            .allowed_tools
            .as_ref()
            .expect("只读类型必须显式白名单");
        for forbidden in [
            tool_names::WRITE_FILE,
            tool_names::EDIT_FILE,
            tool_names::DELETE_FILE,
            tool_names::MOVE_FILE,
            tool_names::RUN_COMMAND,
            tool_names::SUBAGENT,
            tool_names::SUBAGENT_LIST,
            tool_names::SUBAGENT_WAIT,
            tool_names::SUBAGENT_KILL,
            tool_names::SUBAGENT_RESUME,
        ] {
            assert!(
                !allowed.iter().any(|tool| tool == forbidden),
                "{name} 不应包含工具 {forbidden}"
            );
        }
        assert!(allowed.iter().any(|tool| tool == tool_names::READ_FILE));
        assert!(allowed.iter().any(|tool| tool == tool_names::GREP));
    }
}

#[test]
fn custom_profile_can_override_builtin_definition() {
    let mut registry = SubagentRegistry::builtin();
    registry.register(SubagentProfile {
        name: PROFILE_EXPLORE.to_owned(),
        description: "自定义探索类型".to_owned(),
        prompt_template: "自定义提示词".to_owned(),
        allowed_tools: Some(vec![tool_names::READ_FILE.to_owned()]),
        model: None,
        max_model_calls: None,
    });
    let profile = registry.get(PROFILE_EXPLORE).expect("存在");
    assert_eq!(profile.description, "自定义探索类型");
    assert_eq!(profile.allowed_tools, Some(vec!["read_file".to_owned()]));
}

#[test]
fn effective_tools_remove_delegation_tools_at_depth_limit() {
    let registry = SubagentRegistry::builtin();
    let general = registry.get(DEFAULT_SUBAGENT_TYPE).expect("通用类型存在");
    let all_tools = vec![
        tool_names::READ_FILE.to_owned(),
        tool_names::WRITE_FILE.to_owned(),
        tool_names::SUBAGENT.to_owned(),
        tool_names::SUBAGENT_LIST.to_owned(),
        tool_names::SUBAGENT_WAIT.to_owned(),
        tool_names::SUBAGENT_KILL.to_owned(),
        tool_names::SUBAGENT_RESUME.to_owned(),
    ];
    assert_eq!(
        effective_allowed_tools(general, true, &all_tools),
        None,
        "允许继续委派时不限制通用类型工具"
    );
    let restricted = effective_allowed_tools(general, false, &all_tools).expect("必须生成白名单");
    assert_eq!(
        restricted,
        vec![
            tool_names::READ_FILE.to_owned(),
            tool_names::WRITE_FILE.to_owned()
        ],
        "达到深度上限必须剔除全部 subagent* 工具"
    );

    let explore = registry.get(PROFILE_EXPLORE).expect("探索类型存在");
    let explore_allowed = explore.allowed_tools.clone();
    assert_eq!(
        effective_allowed_tools(explore, true, &all_tools),
        explore_allowed
    );
    assert_eq!(
        effective_allowed_tools(explore, false, &all_tools),
        explore_allowed
    );

    let custom = SubagentProfile {
        name: "custom".to_owned(),
        description: "custom".to_owned(),
        prompt_template: "custom".to_owned(),
        allowed_tools: Some(vec![
            tool_names::SUBAGENT.to_owned(),
            tool_names::READ_FILE.to_owned(),
        ]),
        model: None,
        max_model_calls: Some(2),
    };
    assert_eq!(
        effective_allowed_tools(&custom, false, &all_tools),
        Some(vec![tool_names::READ_FILE.to_owned()])
    );
}

fn snapshot(status: SubagentStatus, body: Option<&str>) -> SubagentSnapshot {
    SubagentSnapshot {
        parent_session_id: "parent-1".to_owned(),
        session_id: "child-1".to_owned(),
        subagent_type: DEFAULT_SUBAGENT_TYPE.to_owned(),
        description: "检查 \"引号\"".to_owned(),
        status,
        started_at_ms: 1,
        finished_at_ms: Some(2),
        model_calls: 2,
        final_response: body.map(str::to_owned),
        error: body.map(str::to_owned),
        model: None,
        model_source: None,
        worktree: None,
    }
}

#[test]
fn notification_includes_retained_worktree_metadata() {
    let mut value = snapshot(SubagentStatus::Succeeded, Some("完成"));
    value.worktree = Some(SubagentWorktree {
        name: "subagent-1".to_owned(),
        path: "/repo/.opencreative/worktrees/subagent-1".to_owned(),
        branch: "oc-wt/subagent-1".to_owned(),
        retained: true,
        dirty_files: 1,
        dirty_commits: 0,
    });
    let text = format_notification(&value, 100);
    assert!(text.contains("worktree=\"subagent-1\""));
    assert!(text.contains("worktree_path=\"/repo/.opencreative/worktrees/subagent-1\""));
    assert!(text.contains("worktree_branch=\"oc-wt/subagent-1\""));

    value.worktree.as_mut().expect("worktree").retained = false;
    let cleaned = format_notification(&value, 100);
    assert!(
        !cleaned.contains("worktree="),
        "自动清理的 worktree 不应在通知中返回位置"
    );
}

#[test]
fn notification_frames_result_and_marks_harness_injection() {
    let text = format_notification(&snapshot(SubagentStatus::Succeeded, Some("最终结论")), 100);
    assert!(text.contains("不是用户输入"), "必须声明为 harness 注入");
    assert!(text.contains("<subagent-result session_id=\"child-1\""));
    assert!(text.contains("status=\"succeeded\""));
    assert!(text.contains("description=\"检查 '引号'\""));
    assert!(text.ends_with("最终结论\n</subagent-result>"));

    let cancelled = format_notification(&snapshot(SubagentStatus::Cancelled, None), 100);
    assert!(cancelled.contains("status=\"cancelled\""));
    assert!(cancelled.contains("子代理已取消"));
}

#[test]
fn notification_truncates_long_output_and_uses_fallbacks() {
    let long = "x".repeat(50);
    let text = format_notification(&snapshot(SubagentStatus::Succeeded, Some(&long)), 10);
    assert!(text.contains("xxxxxxxxxx"));
    assert!(text.contains("子代理输出已截断"));
    assert!(!text.contains(&long));

    let failed = format_notification(&snapshot(SubagentStatus::Failed, None), 100);
    assert!(failed.contains("子代理执行失败"));
}
