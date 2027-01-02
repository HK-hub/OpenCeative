//! WP-3 集成测试：项目指令发现、优先级、截断、缓存失效与环境注入。

mod common;

use std::fs;
use std::sync::Arc;

use common::goal_support::{build_harness, system_text};
use common::harness_support::{final_response, tool_response};
use common::{setup_session, temp_root};
use oc_core::harness::context::{
    EnvironmentContextProvider, FileProjectInstructionsLoader, ProjectInstructionsLoader,
    SystemEnvironmentContextProvider,
};
use oc_core::harness::{
    AutoApprovalGateway, ChatProvider, HarnessSettings, MockProvider, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, tools};

#[test]
fn loader_orders_root_to_workspace_and_honors_override_priority() {
    let root = temp_root("oc-instructions-order");
    let project = root.join("nested");
    let workspace = project.join("sub");
    fs::create_dir_all(&workspace).expect("创建工作区");
    fs::write(root.join("AGENTS.md"), "root rules").expect("写入根指令");
    fs::write(project.join("AGENTS.override.md"), "override rules").expect("写入覆盖指令");
    fs::write(project.join("AGENTS.md"), "ignored rules").expect("写入被覆盖指令");
    fs::write(workspace.join("CLAUDE.md"), "sub rules").expect("写入子目录指令");

    let loader = FileProjectInstructionsLoader::with_user_dir(None);
    let instructions = loader.load(&workspace);
    let contents: Vec<&str> = instructions
        .documents
        .iter()
        .map(|document| document.content.as_str())
        .collect();
    assert_eq!(contents, vec!["root rules", "override rules", "sub rules"]);
    let rendered = instructions.render();
    assert!(rendered.contains("项目与仓库约定"));
    assert!(rendered.contains("AGENTS.override.md"));
    assert!(rendered.contains("CLAUDE.md"));
}

#[test]
fn loader_truncates_oversized_file_and_invalidates_cache() {
    let root = temp_root("oc-instructions-budget");
    let content = "x".repeat(70 * 1024);
    fs::write(root.join("AGENTS.md"), &content).expect("写入超限指令");
    let loader = FileProjectInstructionsLoader::with_user_dir(None);
    let first = loader.load(&root);
    let document = first.documents.first().expect("应读到指令");
    assert!(document.truncated, "超限文件应标记截断");
    assert!(document.content.contains("内容已截断"));
    assert!(document.content.len() <= 64 * 1024);

    fs::write(root.join("AGENTS.md"), "new content with different length").expect("更新指令");
    let second = loader.load(&root);
    assert_eq!(
        second.documents[0].content,
        "new content with different length"
    );
}

#[test]
fn environment_snapshot_detects_platform_and_git_branch() {
    let root = temp_root("oc-environment");
    fs::create_dir_all(root.join(".git")).expect("创建 .git");
    fs::write(
        root.join(".git").join("HEAD"),
        "ref: refs/heads/feature/demo\n",
    )
    .expect("写入 HEAD");
    let snapshot =
        SystemEnvironmentContextProvider::new().snapshot(&root, &HarnessSettings::default());
    assert_eq!(snapshot.git_branch.as_deref(), Some("feature/demo"));
    assert!(!snapshot.platform.is_empty());
    assert!(snapshot.render().contains("feature/demo"));
}

#[test]
fn loader_loads_user_global_instructions_first_and_invalidates_cache() {
    let home = temp_root("oc-instructions-global-home");
    let user_dir = home.join(".opencreative");
    fs::create_dir_all(&user_dir).expect("创建全局指令目录");
    fs::write(user_dir.join("AGENTS.md"), "global rules").expect("写入全局指令");
    fs::write(user_dir.join("CLAUDE.md"), "ignored claude rules").expect("写入 CLAUDE.md");
    let workspace = temp_root("oc-instructions-global-work");
    fs::write(workspace.join("AGENTS.md"), "project rules").expect("写入项目指令");

    let loader = FileProjectInstructionsLoader::with_user_dir(Some(user_dir.clone()));
    let instructions = loader.load(&workspace);
    let contents: Vec<&str> = instructions
        .documents
        .iter()
        .map(|document| document.content.as_str())
        .collect();
    assert_eq!(contents, vec!["global rules", "project rules"]);
    assert!(instructions.render().contains("用户全局指令"));
    assert!(!instructions.render().contains("ignored claude rules"));

    fs::write(user_dir.join("AGENTS.override.md"), "global override").expect("写入覆盖指令");
    let updated = loader.load(&workspace);
    assert_eq!(updated.documents.len(), 2);
    assert_eq!(updated.documents[0].content, "global override");
    assert_eq!(updated.documents[1].content, "project rules");
}

#[tokio::test]
async fn harness_turn_injects_project_instructions_and_environment() {
    let root = temp_root("oc-instructions-turn");
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("创建项目目录");
    fs::write(
        project_dir.join("AGENTS.md"),
        "仓库约定：回答必须包含 MAGIC",
    )
    .expect("写入项目指令");
    let database = oc_core::SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "instructions".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project.id,
            title: "instructions".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    let provider = Arc::new(MockProvider::new(vec![final_response("完成")]));
    let provider_dyn: Arc<dyn ChatProvider> = provider.clone();
    let harness = oc_core::harness::Harness::new(
        &repositories,
        provider_dyn,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let driver = oc_core::harness::StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session.id, "开始".to_owned(), cancel_rx)
        .await
        .expect("turn 完成");
    let request = provider
        .recorded_requests()
        .into_iter()
        .next()
        .expect("模型请求");
    let system = request
        .messages
        .iter()
        .filter(|message| message.role == oc_core::harness::ChatRole::System)
        .filter_map(|message| message.text())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(system.contains("仓库约定：回答必须包含 MAGIC"));
    assert!(system.contains("当前运行环境"));
    assert!(system.contains("当前 UTC 日期"));
}

#[tokio::test]
async fn nested_subdirectory_instructions_are_loaded_on_demand() {
    let root = temp_root("oc-instructions-nested");
    let (repositories, session_id) = setup_session(&root).await;
    let project_dir = root.join("project");
    let nested = project_dir.join("src");
    fs::create_dir_all(&nested).expect("创建子目录");
    fs::write(nested.join("AGENTS.md"), "子目录约定：回答必须包含 NESTED").expect("写入嵌套指令");
    fs::write(nested.join("lib.rs"), "pub fn demo() {}").expect("写入源文件");
    let provider = Arc::new(MockProvider::new(vec![
        tool_response("call-read", tools::READ_FILE, r#"{"path":"src/lib.rs"}"#),
        final_response("完成"),
    ]));
    let harness = build_harness(
        &repositories,
        Arc::clone(&provider),
        HarnessSettings::default(),
    );
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    driver
        .run_turn(&session_id, "阅读源码".to_owned(), rx)
        .await
        .expect("turn 完成");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    assert!(
        !system_text(&requests[0]).contains("子目录约定：回答必须包含 NESTED"),
        "未访问子目录前不应注入嵌套指令"
    );
    let second = system_text(&requests[1]);
    assert!(
        second.contains("子目录约定：回答必须包含 NESTED"),
        "{second}"
    );
    assert!(
        second.contains("src") && second.contains("AGENTS.md"),
        "{second}"
    );
}
