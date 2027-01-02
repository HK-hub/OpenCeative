//! 多根工作区端到端：会话附加目录注入系统提示词与文件工具，且不触发额外配置发现。

mod common;

use std::fs;
use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::temp_root;
use oc_core::SqliteDatabase;
use oc_core::harness::prompt_input::{
    DefaultPromptInputResolver, FileCommandCatalog, PromptInputRequest, PromptInputResolver,
    PromptInputSettings,
};
use oc_core::harness::skills::FileSkillCatalog;
use oc_core::harness::tools::StdWorkspaceFs;
use oc_core::harness::{
    AutoApprovalGateway, ChatMessage, ChatProvider, ChatRole, Harness, HarnessSettings,
    MockProvider, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, CreateSessionParams, MessageRole};
use serde_json::json;

fn system_text(messages: &[ChatMessage]) -> String {
    messages
        .iter()
        .filter(|message| message.role == ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n")
}

#[tokio::test]
async fn additional_dir_is_visible_to_prompt_and_read_file_tool() {
    let root = temp_root("oc-additional-dir-e2e");
    let main = root.join("main");
    let extra = root.join("extra");
    fs::create_dir_all(&main).expect("创建主工作区");
    fs::create_dir_all(&extra).expect("创建附加工作区");
    fs::write(extra.join("note.txt"), "extra-content-42").expect("写入附加文件");
    fs::write(extra.join("AGENTS.md"), "EXTRA_CONVENTIONS_SHOULD_NOT_LOAD")
        .expect("写入附加项目指令");
    let extra_text = fs::canonicalize(&extra)
        .expect("规范化附加目录")
        .to_string_lossy()
        .into_owned();
    let extra_file = extra.join("note.txt");
    let database = SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            fs::canonicalize(&main)
                .expect("规范化主工作区")
                .to_string_lossy()
                .into_owned(),
            "multi-root".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "多根工具".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: vec![extra_text.clone()],
            worktree: None,
        })
        .await
        .expect("创建会话");
    let arguments = json!({"path": extra_file.to_string_lossy()}).to_string();
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-1", "read_file", &arguments),
        final_response("已读取"),
    ]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session.id, "读取附加目录文件".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    drop(cancel_tx);

    let requests = provider.recorded_requests();
    assert!(requests.len() >= 2, "应包含工具前与工具后模型请求");
    let first = &requests[0];
    assert!(
        system_text(&first.messages).contains(&extra_text),
        "系统提示词应列出附加授权目录"
    );
    for request in &requests {
        assert!(
            !system_text(&request.messages).contains("EXTRA_CONVENTIONS_SHOULD_NOT_LOAD"),
            "附加目录不得自动加载 AGENTS.md"
        );
    }
    let messages = repositories
        .messages
        .list_messages(&session.id)
        .await
        .expect("读取消息");
    assert!(
        messages.iter().any(|message| {
            message.role == MessageRole::Tool && message.content.contains("extra-content-42")
        }),
        "read_file 应读取附加授权目录中的文件：{messages:?}"
    );
}

#[test]
fn prompt_input_accepts_absolute_mention_inside_additional_dir() {
    let root = temp_root("oc-additional-dir-mention");
    let main = root.join("main");
    let extra = root.join("extra");
    fs::create_dir_all(&main).expect("创建主工作区");
    fs::create_dir_all(&extra).expect("创建附加工作区");
    let file = extra.join("note.txt");
    fs::write(&file, "mention-content-99").expect("写入附加文件");
    let resolver = DefaultPromptInputResolver::new(
        Arc::new(FileSkillCatalog::default()),
        Arc::new(FileCommandCatalog::with_user_root(
            root.join("user-commands"),
        )),
        Arc::new(StdWorkspaceFs),
    );
    let request = PromptInputRequest {
        text: format!("@{}", file.display()),
        attachments: Vec::new(),
        cwd: fs::canonicalize(&main).expect("规范化主目录"),
        additional_dirs: vec![fs::canonicalize(&extra).expect("规范化附加目录")],
        settings: PromptInputSettings::default(),
    };
    let resolved = resolver.resolve(request).expect("解析附加目录绝对引用");
    assert!(resolved.text.contains("mention-content-99"));
}
