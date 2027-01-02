//! Prompt 模板预览与 Memory 管理 RPC 测试。

mod common;

use common::{TEST_AUTH_TOKEN, initialized_state};
use oc_core::CoreService;
use oc_core::harness::memory::{MemoryDraft, MemoryKind, MemoryScope, MemorySource, MemoryTrust};
use oc_protocol::{
    JsonRpcErrorCode, MemoryDeleteParams, MemoryDeleteResult, MemoryListParams, MemoryListResult,
    PromptListResult, PromptPreviewParams, PromptPreviewResult, RequestId, RpcRequest,
    TaskDeleteParams, TaskDeleteResult, TaskListParams, TaskListResult, methods,
};
use serde_json::json;

#[tokio::test]
async fn prompt_list_and_preview_rpc_work() {
    let repositories = common::in_memory_repositories().await;
    let service = CoreService::new(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let list = service
        .handle(
            &mut state,
            RpcRequest::from_params(RequestId::Integer(2), methods::PROMPT_LIST, &json!({}))
                .expect("prompt.list"),
        )
        .await;
    let list: PromptListResult =
        serde_json::from_value(list.result.expect("模板列表")).expect("解析列表");
    assert!(list.templates.len() >= 7);
    assert!(list.templates.iter().any(|template| template.id == "code"));

    let preview = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::PROMPT_PREVIEW,
                &PromptPreviewParams {
                    template_id: "code".to_owned(),
                    workspace: "/workspace/demo".to_owned(),
                    identity: Some("你是测试角色".to_owned()),
                    mode: None,
                },
            )
            .expect("prompt.preview"),
        )
        .await;
    let preview: PromptPreviewResult =
        serde_json::from_value(preview.result.expect("预览结果")).expect("解析预览");
    assert!(preview.rendered.contains("/workspace/demo"));
    assert!(preview.rendered.contains("你是测试角色"));

    let missing = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(4),
                methods::PROMPT_PREVIEW,
                &PromptPreviewParams {
                    template_id: "missing".to_owned(),
                    workspace: "/workspace".to_owned(),
                    identity: None,
                    mode: None,
                },
            )
            .expect("missing preview"),
        )
        .await;
    assert_eq!(
        missing.error.expect("未知模板应失败").code,
        JsonRpcErrorCode::NOT_FOUND
    );
}

#[tokio::test]
async fn memory_list_and_delete_rpc_work() {
    let repositories = common::in_memory_repositories().await;
    let entry = repositories
        .memories
        .upsert(MemoryDraft {
            scope: MemoryScope::User,
            scope_id: "user".to_owned(),
            kind: MemoryKind::Fact,
            content: "用户偏好 Rust".to_owned(),
            importance: 4,
            pinned: false,
            source: MemorySource::Tool,
            trust: MemoryTrust::Verified,
            session_id: None,
        })
        .await
        .expect("写入记忆");
    let service = CoreService::new(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let listed = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::MEMORY_LIST,
                &MemoryListParams {
                    scope: Some("user".to_owned()),
                    scope_id: Some("user".to_owned()),
                    kind: Some("fact".to_owned()),
                    limit: Some(10),
                },
            )
            .expect("memory.list"),
        )
        .await;
    let listed: MemoryListResult =
        serde_json::from_value(listed.result.expect("记忆列表")).expect("解析记忆");
    assert_eq!(listed.entries.len(), 1);
    assert_eq!(listed.entries[0].id, entry.id);
    let deleted = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::MEMORY_DELETE,
                &MemoryDeleteParams {
                    id: entry.id.clone(),
                },
            )
            .expect("memory.delete"),
        )
        .await;
    let deleted: MemoryDeleteResult =
        serde_json::from_value(deleted.result.expect("删除结果")).expect("解析删除");
    assert!(deleted.deleted);
    assert!(
        repositories
            .memories
            .get(&entry.id)
            .await
            .expect("读取记忆")
            .is_none()
    );
}

#[tokio::test]
async fn task_list_and_delete_rpc_work() {
    let repositories = common::in_memory_repositories().await;
    let project_dir = std::env::temp_dir().join(format!("oc-task-rpc-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&project_dir).expect("创建项目目录");
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "task-rpc".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(oc_protocol::CreateSessionParams {
            project_id: project.id,
            title: "task-rpc".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    let task = repositories
        .tasks
        .create(
            &session.id,
            oc_core::harness::tasks::TaskDraft {
                subject: "RPC 任务".to_owned(),
                description: String::new(),
                blocked_by: Vec::new(),
            },
        )
        .await
        .expect("创建任务");
    let service = CoreService::new(
        repositories.clone(),
        TEST_AUTH_TOKEN.to_owned(),
        "0.1.0".to_owned(),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let list = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::TASK_LIST,
                &TaskListParams {
                    session_id: session.id.clone(),
                    status: Some("pending".to_owned()),
                },
            )
            .expect("task.list"),
        )
        .await;
    let list: TaskListResult =
        serde_json::from_value(list.result.expect("任务列表")).expect("解析任务列表");
    assert_eq!(list.tasks.len(), 1);
    assert_eq!(list.tasks[0].id, task.id);
    let delete = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::TASK_DELETE,
                &TaskDeleteParams {
                    session_id: session.id.clone(),
                    id: task.id,
                },
            )
            .expect("task.delete"),
        )
        .await;
    let delete: TaskDeleteResult =
        serde_json::from_value(delete.result.expect("删除结果")).expect("解析删除结果");
    assert!(delete.deleted);
}
