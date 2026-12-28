//! Agent Teams 白盒测试：配置校验、消息帧、工具白名单、预算收敛与枚举映射。

use oc_protocol::tools as tool_names;

use crate::harness::settings::HarnessSettings;
use crate::harness::team::{
    DEFAULT_TEAM_MAX_MEMBERS, DEFAULT_TEAM_MAX_MESSAGE_CHARS, DEFAULT_TEAM_MAX_MODEL_CALLS,
    MAX_TEAM_MAX_MEMBERS, MAX_TEAM_MAX_MESSAGE_CHARS, MAX_TEAM_MAX_MODEL_CALLS,
    MIN_TEAM_MAX_MESSAGE_CHARS, TeamMemberStatus, TeamMessage, TeamMessageKind, TeamSettings,
    format_envelope, format_inbox_prompt, format_initial_prompt, is_lead_target, result_content,
    teammate_allowed_tools, teammate_settings,
};

#[test]
fn team_settings_validate_defaults_and_bounds() {
    let defaults = TeamSettings::default();
    assert!(defaults.validate().is_ok());
    assert!(defaults.enabled);
    assert_eq!(defaults.max_members, DEFAULT_TEAM_MAX_MEMBERS);
    assert_eq!(defaults.max_model_calls, DEFAULT_TEAM_MAX_MODEL_CALLS);
    assert_eq!(defaults.max_message_chars, DEFAULT_TEAM_MAX_MESSAGE_CHARS);
    for invalid in [
        TeamSettings {
            max_members: 0,
            ..defaults
        },
        TeamSettings {
            max_members: MAX_TEAM_MAX_MEMBERS + 1,
            ..defaults
        },
        TeamSettings {
            max_model_calls: 0,
            ..defaults
        },
        TeamSettings {
            max_model_calls: MAX_TEAM_MAX_MODEL_CALLS + 1,
            ..defaults
        },
        TeamSettings {
            max_message_chars: MIN_TEAM_MAX_MESSAGE_CHARS - 1,
            ..defaults
        },
        TeamSettings {
            max_message_chars: MAX_TEAM_MAX_MESSAGE_CHARS + 1,
            ..defaults
        },
    ] {
        assert!(invalid.validate().is_err(), "越界配置必须拒绝：{invalid:?}");
    }
}

#[test]
fn message_frames_declare_harness_injection_and_escape_attrs() {
    let message = sample_message("alice\"x\n", "RESULT-1");
    let envelope = format_envelope(&message);
    assert!(envelope.contains("<teammate-message id=\"m1\" from=\"alice'x \" kind=\"result\""));
    assert!(envelope.contains("sent_at_ms=\"1000\""));
    assert!(envelope.contains("RESULT-1"));
    assert!(envelope.ends_with("</teammate-message>"));

    let prompt = format_inbox_prompt(&[message.clone(), sample_message("bob", "hello")]);
    assert!(prompt.contains("不是用户实时输入"));
    assert!(prompt.contains("不要复述 <teammate-message>"));
    assert_eq!(prompt.matches("<teammate-message ").count(), 2);
    assert!(prompt.contains("from=\"bob\""));

    let initial = format_initial_prompt("alice", "backend\n dev", "TASK-XYZ");
    assert!(initial.contains("你是团队成员 alice（backend  dev）"));
    assert!(initial.contains("TASK-XYZ"));
}

#[test]
fn result_content_handles_empty_error_and_truncation() {
    assert_eq!(result_content("", None, 100), "(无输出)");
    assert_eq!(result_content("ok", None, 100), "ok");
    assert!(result_content("", Some("boom"), 100).contains("执行失败：boom"));
    let truncated = result_content(&"x".repeat(50), None, 10);
    assert_eq!(truncated.chars().count(), 10);
    assert!(truncated.ends_with("..."));
}

#[test]
fn teammate_tool_whitelist_excludes_delegation_and_cron() {
    let names: Vec<String> = [
        tool_names::SPAWN_TEAMMATE,
        tool_names::SUBAGENT,
        tool_names::SUBAGENT_LIST,
        tool_names::SUBAGENT_WAIT,
        tool_names::SUBAGENT_KILL,
        tool_names::CRON_CREATE,
        tool_names::CRON_LIST,
        tool_names::CRON_DELETE,
        tool_names::SEND_MESSAGE,
        tool_names::CHECK_INBOX,
        tool_names::TEAM_LIST,
        tool_names::TASK_CREATE,
        tool_names::READ_FILE,
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let allowed = teammate_allowed_tools(&names);
    for excluded in [
        tool_names::SPAWN_TEAMMATE,
        tool_names::SUBAGENT,
        tool_names::SUBAGENT_LIST,
        tool_names::SUBAGENT_WAIT,
        tool_names::SUBAGENT_KILL,
        tool_names::CRON_CREATE,
        tool_names::CRON_LIST,
        tool_names::CRON_DELETE,
    ] {
        assert!(
            !allowed.iter().any(|name| name == excluded),
            "teammate 不应拥有 {excluded}"
        );
    }
    for kept in [
        tool_names::SEND_MESSAGE,
        tool_names::CHECK_INBOX,
        tool_names::TEAM_LIST,
        tool_names::TASK_CREATE,
        tool_names::READ_FILE,
    ] {
        assert!(allowed.iter().any(|name| name == kept), "缺少 {kept}");
    }
}

#[test]
fn teammate_settings_cap_model_calls() {
    let base = HarnessSettings {
        team: TeamSettings {
            max_model_calls: 3,
            ..TeamSettings::default()
        },
        ..HarnessSettings::default()
    };
    let child = teammate_settings(&base);
    assert_eq!(child.agent.max_model_calls, 3);
    let base2 = HarnessSettings {
        agent: oc_agent::AgentSettings {
            max_model_calls: 2,
            ..HarnessSettings::default().agent
        },
        ..base
    };
    assert_eq!(teammate_settings(&base2).agent.max_model_calls, 2);
    assert!(child.team == base.team);
}

#[test]
fn status_kind_and_lead_target_round_trip() {
    for status in [
        TeamMemberStatus::Running,
        TeamMemberStatus::Idle,
        TeamMemberStatus::Failed,
        TeamMemberStatus::Cancelled,
    ] {
        assert_eq!(TeamMemberStatus::parse(status.as_str()), Some(status));
    }
    for kind in [TeamMessageKind::Message, TeamMessageKind::Result] {
        assert_eq!(TeamMessageKind::parse(kind.as_str()), Some(kind));
    }
    assert!(is_lead_target("lead"));
    assert!(is_lead_target("TEAM-LEAD"));
    assert!(!is_lead_target("alice"));
    assert!(TeamMemberStatus::Idle.is_active());
    assert!(!TeamMemberStatus::Failed.is_active());
}

fn sample_message(sender: &str, content: &str) -> TeamMessage {
    TeamMessage {
        id: "m1".to_owned(),
        team_id: "lead-session".to_owned(),
        sender_session_id: "alice-session".to_owned(),
        sender_name: sender.to_owned(),
        recipient_session_id: "lead-session".to_owned(),
        recipient_name: "lead".to_owned(),
        kind: TeamMessageKind::Result,
        content: content.to_owned(),
        created_at_ms: 1_000,
        delivered_at_ms: None,
    }
}
