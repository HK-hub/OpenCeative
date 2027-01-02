//! Harness P2 运行时测试：瞬时流事件、命令 Hook 与 Skill 工具约束。

mod common;

use std::sync::Arc;
use std::{fs, path::Path};

use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, Harness, HarnessSettings, HookCommandConfig, HooksSettings, MockProvider,
    StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, TransientEvent, TurnResultStatus, tools};

fn print_json_command(path: &Path, payload: &str) -> Vec<String> {
    fs::write(path, payload).expect("写入 Hook 输出文件");
    let path = path.to_string_lossy().into_owned();
    #[cfg(windows)]
    {
        vec!["cmd".to_owned(), "/C".to_owned(), "type".to_owned(), path]
    }
    #[cfg(not(windows))]
    {
        vec!["/bin/cat".to_owned(), path]
    }
}

#[tokio::test]
async fn streaming_turn_publishes_transient_text_delta() {
    let root = temp_root("oc-p2-delta");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("流式文本")]));
    let harness = Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let mut deltas = harness.loop_runtime.transient_events.subscribe();
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn(&session_id, "流式回答".to_owned(), rx)
        .await
        .expect("turn 完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let mut texts = Vec::new();
    while let Ok(notification) = deltas.try_recv() {
        if let TransientEvent::ModelTextDelta { delta } = notification.event {
            assert!(notification.seq >= 1);
            texts.push(delta);
        }
    }
    assert_eq!(texts, vec!["流式文本".to_owned()]);
}

#[tokio::test]
async fn command_hook_blocks_matching_tool_before_side_effect() {
    let root = temp_root("oc-p2-hook-block");
    let (repositories, session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call_1",
            tools::WRITE_FILE,
            r#"{"path":"blocked.txt","content":"x"}"#,
        ),
        final_response("已处理阻断"),
    ]));
    let settings = HarnessSettings {
        hooks: HooksSettings {
            commands: vec![HookCommandConfig {
                id: "block-write".to_owned(),
                enabled: true,
                events: vec!["PreToolUse".to_owned()],
                matcher: Some("write_file".to_owned()),
                command: print_json_command(
                    &root.join("hook-output.json"),
                    r#"{"decision":"block","reason":"禁止写入"}"#,
                ),
                timeout_ms: 5_000,
                ..HookCommandConfig::default()
            }],
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider.clone(),
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "写入文件".to_owned(), rx)
        .await
        .expect("turn 应在阻断后完成");
    assert!(!project_dir.join("blocked.txt").exists());
    let requests = provider.recorded_requests();
    assert!(
        requests[1].messages.iter().any(|message| {
            message.role == oc_core::harness::ChatRole::Tool
                && message
                    .text()
                    .is_some_and(|content| content.contains("工具被 Hook 阻断"))
        }),
        "工具结果应回传 Hook 阻断原因"
    );
}

#[tokio::test]
async fn command_hook_injects_context_on_user_prompt() {
    let root = temp_root("oc-p2-hook-inject");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let settings = HarnessSettings {
        hooks: HooksSettings {
            commands: vec![HookCommandConfig {
                id: "inject".to_owned(),
                enabled: true,
                events: vec!["UserPromptSubmit".to_owned()],
                command: print_json_command(
                    &root.join("hook-output.json"),
                    r#"{"additionalContext":"命令Hook注入内容"}"#,
                ),
                ..HookCommandConfig::default()
            }],
            ..HooksSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        provider.clone(),
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "检查".to_owned(), rx)
        .await
        .expect("turn 完成");
    let request = &provider.recorded_requests()[0];
    assert!(request.messages.iter().any(|message| {
        message.role == oc_core::harness::ChatRole::System
            && message
                .text()
                .is_some_and(|text| text.contains("命令Hook注入内容"))
    }));
}

#[tokio::test]
async fn loaded_skill_restricts_visible_tools() {
    let root = temp_root("oc-p2-skill-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    let skill_dir = project_dir
        .join(".opencreative")
        .join("skills")
        .join("deploy");
    std::fs::create_dir_all(&skill_dir).expect("创建技能目录");
    std::fs::write(
        skill_dir.join("SKILL.md"),
        "---\nname: deploy\ndescription: 部署流程\nallowed-tools: read_file grep\n---\n\n只读部署检查。\n",
    )
    .expect("写入技能");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call_1", tools::LOAD_SKILL, r#"{"name":"deploy"}"#),
        final_response("完成"),
    ]));
    let harness = Harness::new(
        &repositories,
        provider.clone(),
        HarnessSettings {
            skills: oc_core::harness::SkillSettings {
                enabled: true,
                ..oc_core::harness::SkillSettings::default()
            },
            ..HarnessSettings::default()
        },
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "部署".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    let second_tools: Vec<&str> = requests[1]
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert!(second_tools.contains(&tools::READ_FILE));
    assert!(second_tools.contains(&tools::GREP));
    assert!(second_tools.contains(&tools::LOAD_SKILL));
    assert!(!second_tools.contains(&tools::WRITE_FILE));
    assert!(!second_tools.contains(&tools::RUN_COMMAND));
}
