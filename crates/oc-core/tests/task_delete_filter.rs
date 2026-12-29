//! 任务板 P1 测试：task_delete 依赖保护与 task_list 状态过滤。

mod common;

use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::harness::tasks::TaskDraft;
use oc_core::harness::tools::{BuiltinToolDeps, InMemoryToolRegistry};
use oc_core::harness::{HarnessSettings, NativeExecutionEnvironment, ToolContext, ToolRegistry};
use oc_protocol::tools;
use serde_json::json;

#[tokio::test]
async fn task_delete_enforces_dependencies_and_list_filters_status() {
    let root = temp_root("oc-task-delete");
    let (repositories, session_id) = setup_session(&root).await;
    let dependency = repositories
        .tasks
        .create(
            &session_id,
            TaskDraft {
                subject: "依赖任务".to_owned(),
                description: "被依赖".to_owned(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建依赖任务");
    let dependent = repositories
        .tasks
        .create(
            &session_id,
            TaskDraft {
                subject: "后续任务".to_owned(),
                description: "依赖前者".to_owned(),
                blocked_by: vec![dependency.id.clone()],
            },
        )
        .await
        .expect("创建后续任务");
    let registry = InMemoryToolRegistry::builtin_code_with_deps(BuiltinToolDeps {
        tasks: Some(Arc::clone(&repositories.tasks)),
        ..BuiltinToolDeps::default()
    });
    let delete_tool = registry.get(tools::TASK_DELETE).expect("task_delete");
    let list_tool = registry.get(tools::TASK_LIST).expect("task_list");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        root.join("project"),
        Arc::new(HarnessSettings::default()),
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("工具上下文")
    .with_session_id(session_id.clone());

    let blocked = delete_tool
        .execute(&context, json!({"id": dependency.id}))
        .await;
    assert!(blocked.is_err(), "被依赖任务必须拒绝删除");
    let deleted = delete_tool
        .execute(&context, json!({"id": dependent.id}))
        .await
        .expect("删除后续任务");
    assert!(!deleted.is_error, "{}", deleted.content);
    let deleted = delete_tool
        .execute(&context, json!({"id": dependency.id}))
        .await
        .expect("删除无依赖任务");
    assert!(!deleted.is_error, "{}", deleted.content);

    repositories
        .tasks
        .create(
            &session_id,
            TaskDraft {
                subject: "待认领任务".to_owned(),
                description: "过滤测试".to_owned(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建待认领任务");
    let pending = list_tool
        .execute(&context, json!({"status": "pending"}))
        .await
        .expect("过滤 pending");
    assert!(pending.content.contains("待认领任务"));
    let completed = list_tool
        .execute(&context, json!({"status": "completed"}))
        .await
        .expect("过滤 completed");
    assert!(completed.content.contains("没有任务"));
}
