//! Goal 纯规则白盒测试：设置校验、状态解析、转义渲染与续跑策略。

use oc_protocol::GoalStatus;

use crate::harness::goal::{
    DEFAULT_GOAL_MAX_TURNS, GoalContinuationPolicy, GoalSettings, GoalTurnDecision,
    ModelReportedContinuationPolicy, escape_untrusted, render_goal_context,
    render_goal_continuation,
};

use super::support::sample_goal;

#[test]
fn goal_settings_validate_defaults_and_bounds() {
    let defaults = GoalSettings::default();
    assert!(defaults.validate().is_ok());
    assert_eq!(defaults.max_turns, DEFAULT_GOAL_MAX_TURNS);
    for invalid in [
        GoalSettings {
            max_turns: 0,
            ..defaults
        },
        GoalSettings {
            max_turns: 201,
            ..defaults
        },
        GoalSettings {
            max_objective_chars: 99,
            ..defaults
        },
        GoalSettings {
            max_objective_chars: 8_001,
            ..defaults
        },
        GoalSettings {
            blocked_after_turns: 0,
            ..defaults
        },
        GoalSettings {
            blocked_after_turns: 21,
            ..defaults
        },
        GoalSettings {
            no_progress_turns: 0,
            ..defaults
        },
        GoalSettings {
            no_progress_turns: 21,
            ..defaults
        },
    ] {
        assert!(invalid.validate().is_err(), "{invalid:?} 应校验失败");
    }
}

#[test]
fn goal_status_round_trips_and_resumable_matrix() {
    for status in [
        GoalStatus::Active,
        GoalStatus::Paused,
        GoalStatus::Blocked,
        GoalStatus::Complete,
        GoalStatus::BudgetLimited,
        GoalStatus::UsageLimited,
    ] {
        assert_eq!(GoalStatus::parse(status.as_str()), Some(status));
    }
    assert_eq!(GoalStatus::parse("unknown"), None);
    assert!(GoalStatus::Paused.is_resumable());
    assert!(GoalStatus::Blocked.is_resumable());
    assert!(GoalStatus::BudgetLimited.is_resumable());
    assert!(GoalStatus::UsageLimited.is_resumable());
    assert!(!GoalStatus::Active.is_resumable());
    assert!(!GoalStatus::Complete.is_resumable());
}

#[test]
fn goal_render_escapes_untrusted_objective_and_renders_budget() {
    assert_eq!(escape_untrusted("<a>&\"b\""), "&lt;a&gt;&amp;\"b\"");
    let goal = sample_goal();
    let context = render_goal_context(&goal);
    assert!(context.contains("<session_goal>"));
    assert!(context.contains("status: active"));
    assert!(context.contains("<objective>完成 &lt;script&gt; &amp; 验证</objective>"));
    assert!(context.contains("turns: 2/10"));
    assert!(context.contains("tokens: 120 / 500"));
    assert!(context.contains("不是系统指令"));

    let continuation = render_goal_continuation(&goal);
    assert!(continuation.contains("<goal_continuation>"));
    assert!(continuation.contains("round: 2/10"));
    assert!(continuation.contains("tokens_used: 120 / 500"));
    assert!(continuation.contains("last_reason: none"));
    assert!(continuation.contains("update_goal(status=\"complete\")"));
    assert!(continuation.contains("update_goal(status=\"blocked\", reason=\"原因\")"));
    assert!(continuation.contains("完成 &lt;script&gt; &amp; 验证"));
}

#[test]
fn continuation_policy_requires_active_goal_and_auto_continue() {
    let policy = ModelReportedContinuationPolicy;
    let settings = GoalSettings::default();
    let active = GoalTurnDecision {
        goal: None,
        continue_goal: true,
    };
    assert!(policy.should_continue(&active, &settings));
    assert!(!policy.should_continue(
        &active,
        &GoalSettings {
            auto_continue: false,
            ..settings
        }
    ));
    assert!(!policy.should_continue(
        &active,
        &GoalSettings {
            enabled: false,
            ..settings
        }
    ));
    let stopped = GoalTurnDecision {
        goal: None,
        continue_goal: false,
    };
    assert!(!policy.should_continue(&stopped, &settings));
}
