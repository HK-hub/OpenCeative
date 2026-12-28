//! 任务系统集成测试：仓储持久化、任务工具与依赖阻塞、Harness 工具注册。

mod common;

use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, BuiltinToolDeps, HarnessSettings, InMemoryToolRegistry,
    NativeExecutionEnvironment, TaskDraft, TaskStatus, ToolContext, ToolRegistry,
};
use oc_protocol::{ApprovalDecision, tools};

async fn context_for(root: &std::path::Path, session_id: &str) -> ToolContext {
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    ToolContext::new(
        root.join("project"),
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
    .with_session_id(session_id)
}

#[tokio::test]
async fn repository_persists_tasks_with_dependencies() {
    let root = temp_root("oc-tasks-repository");
    let (repositories, session_id) = setup_session(&root).await;
    let first = repositories
        .tasks
        .create(
            &session_id,
            TaskDraft {
                subject: "调研".to_owned(),
                description: "先看现状".to_owned(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务");
    assert_eq!(first.status, TaskStatus::Pending);

    let second = repositories
        .tasks
        .create(
            &session_id,
            TaskDraft {
                subject: "实现".to_owned(),
                description: String::new(),
                blocked_by: vec![first.id.clone()],
            },
        )
        .await
        .expect("创建依赖任务");
    assert_eq!(second.blocked_by, vec![first.id.clone()]);

    let listed = repositories
        .tasks
        .list(&session_id)
        .await
        .expect("列举任务");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, first.id, "按创建顺序返回");

    let updated = repositories
        .tasks
        .update_status(&session_id, &second.id, TaskStatus::InProgress)
        .await
        .expect("更新状态")
        .expect("任务存在");
    assert_eq!(updated.status, TaskStatus::InProgress);

    let fetched = repositories
        .tasks
        .get(&session_id, &first.id)
        .await
        .expect("读取任务")
        .expect("任务存在");
    assert_eq!(fetched.subject, "调研");
    assert!(
        repositories
            .tasks
            .get("other-session", &first.id)
            .await
            .expect("跨会话查询")
            .is_none(),
        "任务按会话隔离"
    );
}

#[tokio::test]
async fn tools_enforce_dependencies_and_expose_task_get() {
    let root = temp_root("oc-tasks-tools");
    let (repositories, session_id) = setup_session(&root).await;
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        tasks: Some(Arc::clone(&repositories.tasks)),
        ..BuiltinToolDeps::default()
    });
    let context = context_for(&root, &session_id).await;

    let create = registry.get(tools::TASK_CREATE).expect("注册 task_create");
    let created = create
        .execute(&context, serde_json::json!({"subject": "第一步"}))
        .await
        .expect("执行 task_create");
    assert!(!created.is_error, "创建失败：{}", created.content);
    let first_id = repositories
        .tasks
        .list(&session_id)
        .await
        .expect("列举")
        .first()
        .cloned()
        .expect("存在任务")
        .id;

    let blocked = create
        .execute(
            &context,
            serde_json::json!({"subject": "第二步", "blocked_by": [first_id.clone()]}),
        )
        .await
        .expect("执行 task_create");
    assert!(!blocked.is_error);
    let second_id = repositories
        .tasks
        .list(&session_id)
        .await
        .expect("列举")
        .last()
        .cloned()
        .expect("存在任务")
        .id;

    let update = registry.get(tools::TASK_UPDATE).expect("注册 task_update");
    let rejected = update
        .execute(
            &context,
            serde_json::json!({"id": second_id.clone(), "status": "in_progress"}),
        )
        .await
        .expect_err("依赖未完成必须拒绝");
    assert!(
        rejected.to_string().contains("仍被阻塞"),
        "错误信息应说明被阻塞：{rejected}"
    );

    let finished = update
        .execute(
            &context,
            serde_json::json!({"id": first_id.clone(), "status": "completed"}),
        )
        .await
        .expect("完成第一步");
    assert!(!finished.is_error, "完成失败：{}", finished.content);

    let started = update
        .execute(
            &context,
            serde_json::json!({"id": second_id.clone(), "status": "in_progress"}),
        )
        .await
        .expect("开始第二步");
    assert!(!started.is_error, "依赖完成后应可开始：{}", started.content);

    let get = registry.get(tools::TASK_GET).expect("注册 task_get");
    let detail = get
        .execute(&context, serde_json::json!({"id": second_id.clone()}))
        .await
        .expect("执行 task_get");
    assert!(!detail.is_error);
    assert!(detail.content.contains("status: in_progress"));
    assert!(detail.content.contains(&first_id));

    let list = registry.get(tools::TASK_LIST).expect("注册 task_list");
    let listed = list
        .execute(&context, serde_json::json!({}))
        .await
        .expect("执行 task_list");
    assert!(listed.content.contains("第一步") && listed.content.contains("第二步"));
}

#[tokio::test]
async fn harness_assembly_registers_task_tools() {
    let repositories = oc_core::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库")
        .repositories();
    let provider: Arc<dyn oc_core::harness::ChatProvider> =
        Arc::new(oc_core::harness::MockProvider::new(vec![]));
    let harness = oc_core::harness::Harness::new(
        &repositories,
        provider,
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    let names = harness.tools.names();
    for expected in [
        tools::TASK_CREATE,
        tools::TASK_GET,
        tools::TASK_UPDATE,
        tools::TASK_LIST,
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "缺少工具 {expected}"
        );
    }
}
