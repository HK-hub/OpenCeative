//! 多模态提示词输入集成测试：@文件、$Skill、/命令、Inbox 与失败路径。

mod common;

use std::fs;
use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::domain::repositories::{InboxDelivery, InboxEnqueue, InboxPriority};
use oc_core::harness::{
    AgentLoopDeps, AutoApprovalGateway, ChatContentPart, ChatProvider, ChatRequest, ChatRole,
    DefaultPromptInputResolver, FileCommandCatalog, FileSkillCatalog, Harness, HarnessSettings,
    HookRegistry, InMemoryToolRegistry, LoopRuntime, MockProvider, PromptInputSettings,
    RulePolicyEvaluator, StateMachineAgentLoop, StdWorkspaceFs, default_code_rules,
};
use oc_protocol::{
    ApprovalDecision, MessageAttachment, MessageAttachmentKind, MessageRole, TurnResultStatus,
    tools,
};

const PNG_MAGIC: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x01];

fn build_driver(
    repositories: &Repositories,
    provider: Arc<MockProvider>,
    root: &Path,
    settings: HarnessSettings,
) -> StateMachineAgentLoop {
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let mut runtime = LoopRuntime::for_repositories(&provider_dyn, repositories);
    runtime.prompt_input = Arc::new(DefaultPromptInputResolver::new(
        Arc::new(FileSkillCatalog::default()),
        Arc::new(FileCommandCatalog::with_user_root(
            root.join("user-commands"),
        )),
        Arc::new(StdWorkspaceFs),
    ));
    StateMachineAgentLoop::with_runtime(
        AgentLoopDeps {
            repositories: repositories.clone(),
            provider: provider_dyn,
            tools: Arc::new(InMemoryToolRegistry::builtin_code()),
            policy: Arc::new(RulePolicyEvaluator::new(default_code_rules())),
            approvals: Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
            settings: Arc::new(settings),
            hooks: Arc::new(HookRegistry::empty()),
        },
        Arc::new(runtime),
    )
}

fn send_input(message: &oc_core::harness::ChatMessage) -> String {
    let mut text = String::new();
    for part in &message.content {
        if let ChatContentPart::Text { text: value } = part {
            text.push_str(value);
        }
    }
    text
}

fn user_text(request: &ChatRequest) -> String {
    request
        .messages
        .iter()
        .rev()
        .find(|message| message.role == ChatRole::User)
        .map(send_input)
        .unwrap_or_default()
}

fn write_skill(project_dir: &Path, name: &str, extra_frontmatter: &str, body: &str) {
    let dir = project_dir.join(".opencreative").join("skills").join(name);
    fs::create_dir_all(&dir).expect("创建技能目录");
    fs::write(
        dir.join("SKILL.md"),
        format!(
            "---\nname: {name}\ndescription: {name} 流程\n{extra_frontmatter}\n---\n\n{body}\n"
        ),
    )
    .expect("写入 SKILL.md");
}

fn write_command(project_dir: &Path, relative: &str, content: &str) {
    let path = project_dir
        .join(".opencreative")
        .join("commands")
        .join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("创建命令目录");
    }
    fs::write(path, content).expect("写入命令文件");
}

#[tokio::test]
async fn file_mentions_inline_text_and_project_image_into_next_request() {
    let root = temp_root("oc-prompt-files");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::write(
        project.join("notes.txt"),
        "line-1\nline-2\nline-3\nline-4\n",
    )
    .expect("写文本");
    fs::write(project.join("image.png"), PNG_MAGIC).expect("写图片");
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let harness = Harness::new(
        &repositories,
        Arc::clone(&provider) as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let explicit = MessageAttachment {
        kind: MessageAttachmentKind::File,
        name: Some("manual.txt".to_owned()),
        mime_type: "text/plain".to_owned(),
        data_base64: Some(base64::engine::general_purpose::STANDARD.encode("manual-body")),
        url: None,
    };
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let result = driver
        .run_turn_with_attachments(
            &session_id,
            "请阅读 @notes.txt#L2-L3 和 @image.png".to_owned(),
            vec![explicit],
            rx,
        )
        .await
        .expect("turn 应完成");
    assert_eq!(result.status, TurnResultStatus::Completed);
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 1);
    let message = requests[0]
        .messages
        .iter()
        .find(|message| message.role == ChatRole::User)
        .expect("用户消息");
    let text = send_input(message);
    assert!(
        text.contains("<file path=\"notes.txt\" lines=\"2-3\">\nline-2\nline-3\n</file>"),
        "{text}"
    );
    assert!(text.contains("attachment=\"image\""), "{text}");
    assert!(
        text.contains("<file path=\"image.png\" mime=\"image/png\""),
        "{text}"
    );
    assert!(
        message
            .content
            .iter()
            .any(|part| matches!(part, ChatContentPart::Image { .. })),
        "应携带图片内容块"
    );
    assert!(
        message
            .content
            .iter()
            .any(|part| matches!(part, ChatContentPart::File { .. })),
        "显式文件附件应保留"
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    let persisted = messages
        .iter()
        .find(|message| message.role == MessageRole::User)
        .expect("用户消息应持久化");
    assert_eq!(persisted.attachments.len(), 2);
    assert!(
        persisted
            .attachments
            .iter()
            .any(|attachment| attachment.mime_type == "image/png")
    );
}

#[tokio::test]
async fn explicit_skills_inject_body_apply_model_and_restrict_tools() {
    let root = temp_root("oc-prompt-skills");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    write_skill(
        &project,
        "deploy",
        "allowed-tools: read_file grep\nmodel: skill-model-x",
        "DEPLOY_SKILL_BODY",
    );
    write_skill(
        &project,
        "user-only",
        "disable-model-invocation: true",
        "USER_ONLY_BODY",
    );
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let driver = build_driver(
        &repositories,
        Arc::clone(&provider),
        &root,
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "请执行 $deploy 和 $user-only".to_owned(), rx)
        .await
        .expect("turn 应完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].model, "skill-model-x");
    let text = user_text(&requests[0]);
    assert!(text.contains("DEPLOY_SKILL_BODY"), "{text}");
    assert!(
        text.contains("USER_ONLY_BODY"),
        "显式调用应允许禁用自动调用的技能：{text}"
    );
    assert!(text.contains("<skill name=\"deploy\""), "{text}");
    let names: Vec<_> = requests[0]
        .tools
        .iter()
        .map(|tool| tool.name.as_str())
        .collect();
    assert!(names.contains(&tools::READ_FILE), "{names:?}");
    assert!(names.contains(&tools::GREP), "{names:?}");
    assert!(
        !names.contains(&tools::WRITE_FILE),
        "工具白名单应收窄：{names:?}"
    );
}

#[tokio::test]
async fn custom_commands_and_help_expand_with_file_mentions() {
    let root = temp_root("oc-prompt-commands");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::write(project.join("notes.txt"), "notes-body").expect("写文本");
    write_skill(&project, "deploy", "", "DEPLOY_BODY");
    write_command(
        &project,
        "review.md",
        "---\ndescription: 审查改动\n---\nReview $ARGUMENTS against @notes.txt",
    );
    write_command(&project, "team/review.md", "Team review $1");
    let provider = Arc::new(MockProvider::new(vec![
        final_response("完成一"),
        final_response("完成二"),
        final_response("完成三"),
    ]));
    let driver = build_driver(
        &repositories,
        Arc::clone(&provider),
        &root,
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "/review 当前改动".to_owned(), rx)
        .await
        .expect("自定义命令应完成");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "/team:review src".to_owned(), rx)
        .await
        .expect("嵌套命令应完成");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "/help".to_owned(), rx)
        .await
        .expect("/help 应完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3);
    let review = user_text(&requests[0]);
    assert!(
        review.contains("Review 当前改动 against @notes.txt"),
        "{review}"
    );
    assert!(
        review.contains("<file path=\"notes.txt\">\nnotes-body\n</file>"),
        "{review}"
    );
    assert!(user_text(&requests[1]).contains("Team review src"));
    let help = user_text(&requests[2]);
    assert!(help.contains("内置命令"), "{help}");
    assert!(help.contains("- /skill <name> [args]"), "{help}");
    assert!(help.contains("- /team:review：自定义命令"), "{help}");
    assert!(help.contains("- deploy：deploy 流程"), "{help}");
}

#[tokio::test]
async fn unknown_command_and_path_escape_fail_without_persisting_messages() {
    let root = temp_root("oc-prompt-errors");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(MockProvider::new(Vec::new()));
    let driver = build_driver(
        &repositories,
        Arc::clone(&provider),
        &root,
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "/missing 参数".to_owned(), rx)
        .await
        .expect_err("未知命令必须报错");
    assert_eq!(error.failure_code(), "prompt_input_error");
    assert!(error.to_string().contains("未知斜杠命令"));
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = driver
        .run_turn(&session_id, "读取 @../outside.txt".to_owned(), rx)
        .await
        .expect_err("越界路径必须报错");
    assert_eq!(error.failure_code(), "prompt_input_error");
    assert!(error.to_string().contains("超出工作区"));
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(messages.is_empty(), "解析失败不得写入用户消息");
    assert!(provider.recorded_requests().is_empty());
}

#[tokio::test]
async fn inbox_batch_resolves_mentions_before_persistence_and_delivery() {
    let root = temp_root("oc-prompt-inbox");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::write(project.join("notes.txt"), "inbox-file-body").expect("写文本");
    let item = repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "请看 @notes.txt".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("入队")
        .item;
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let driver = build_driver(
        &repositories,
        Arc::clone(&provider),
        &root,
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_inbox_turn(&session_id, rx)
        .await
        .expect("Inbox turn 应完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 1);
    let text = user_text(&requests[0]);
    assert!(
        text.contains("<file path=\"notes.txt\">\ninbox-file-body\n</file>"),
        "{text}"
    );
    let delivered = repositories
        .inbox
        .get(&session_id, &item.id)
        .await
        .expect("读取 Inbox")
        .expect("Inbox 项存在");
    assert_eq!(delivered.content, "请看 @notes.txt", "队列原文保持用户输入");
    assert!(delivered.delivered_message_id.is_some());
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(
        messages
            .iter()
            .any(|message| message.role == MessageRole::User
                && message.content.contains("inbox-file-body"))
    );
}

#[tokio::test]
async fn directory_listing_and_truncated_text_are_bounded() {
    let root = temp_root("oc-prompt-directory");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::create_dir_all(project.join("docs")).expect("创建目录");
    fs::write(project.join("docs").join("a.md"), "a").expect("写文件");
    fs::write(project.join("docs").join("b.txt"), "b").expect("写文件");
    fs::write(project.join("long.txt"), "0123456789").expect("写长文本");
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let settings = HarnessSettings {
        prompt_input: PromptInputSettings {
            max_file_bytes: 4,
            ..PromptInputSettings::default()
        },
        ..HarnessSettings::default()
    };
    let driver = build_driver(&repositories, Arc::clone(&provider), &root, settings);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "查看 @docs 和 @long.txt".to_owned(), rx)
        .await
        .expect("turn 应完成");
    let requests = provider.recorded_requests();
    let text = user_text(&requests[0]);
    assert!(text.contains("<directory path=\"docs\">\n"), "{text}");
    assert!(text.contains("a.md"), "{text}");
    assert!(text.contains("b.txt"), "{text}");
    assert!(
        text.contains("<file path=\"long.txt\" truncated=\"true\">\n0123"),
        "{text}"
    );
    assert!(text.contains("prompt_input 上限截断"), "{text}");
}

#[tokio::test]
async fn boundary_steer_resolves_file_and_skill_mid_turn() {
    let root = temp_root("oc-prompt-steer");
    let (repositories, session_id) = setup_session(&root).await;
    let project = root.join("project");
    fs::write(project.join("notes.txt"), "steer-file-body").expect("写文本");
    write_skill(&project, "late", "model: late-model", "LATE_SKILL_BODY");
    let steer = repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "$late 阅读 @notes.txt".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Steer,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("入队 steer")
        .item;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-read", tools::READ_FILE, r#"{"path":"notes.txt"}"#),
        final_response("完成"),
    ]));
    let driver = build_driver(
        &repositories,
        Arc::clone(&provider),
        &root,
        HarnessSettings::default(),
    );
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "先读取文件".to_owned(), rx)
        .await
        .expect("turn 应完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[1].model, "late-model",
        "steer 中的 Skill 应在下一模型步生效"
    );
    let text = user_text(&requests[1]);
    assert!(text.contains("LATE_SKILL_BODY"), "{text}");
    assert!(
        text.contains("<file path=\"notes.txt\">\nsteer-file-body\n</file>"),
        "{text}"
    );
    let delivered = repositories
        .inbox
        .get(&session_id, &steer.id)
        .await
        .expect("读取 Inbox")
        .expect("Inbox 存在");
    assert!(delivered.delivered_message_id.is_some());
}
