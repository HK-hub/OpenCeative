//! 任务系统集成测试：仓储持久化、认领与 CAS 流转、任务工具与 Harness 工具注册。

mod common;

use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::harness::{
    AutoApprovalGateway, BuiltinToolDeps, HarnessSettings, InMemoryToolRegistry,
    NativeExecutionEnvironment, TaskClaimOutcome, TaskClaimRequest, TaskDraft, TaskOwner,
    TaskStatus, TaskStatusOutcome, TaskUpdateRequest, ToolContext, ToolRegistry,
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

fn owner(id: &str) -> TaskOwner {
    TaskOwner::new(id, Some(id.to_owned()))
}

#[tokio::test]
async fn repository_persists_tasks_with_claim_and_revision_cas() {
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
    assert_eq!(first.revision, 1);
    assert!(first.owner.is_none());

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

    let blocked = repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: session_id.clone(),
            task_id: Some(second.id.clone()),
            owner: owner("alice"),
            expected_revision: Some(1),
        })
        .await
        .expect("认领被阻塞任务");
    assert!(matches!(blocked, TaskClaimOutcome::Blocked { .. }));

    let TaskClaimOutcome::Claimed(claimed) = repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: session_id.clone(),
            task_id: Some(first.id.clone()),
            owner: owner("alice"),
            expected_revision: Some(1),
        })
        .await
        .expect("认领第一条")
    else {
        panic!("应认领成功");
    };
    assert_eq!(claimed.status, TaskStatus::InProgress);
    assert_eq!(claimed.revision, 2);
    assert_eq!(claimed.owner.as_ref().map(TaskOwner::label), Some("alice"));

    let TaskStatusOutcome::Updated(completed) = repositories
        .tasks
        .update_status(TaskUpdateRequest {
            board_session_id: session_id.clone(),
            task_id: first.id.clone(),
            status: TaskStatus::Completed,
            actor: owner("alice"),
            expected_revision: 2,
        })
        .await
        .expect("完成第一条")
    else {
        panic!("应更新成功");
    };
    assert_eq!(completed.status, TaskStatus::Completed);
    assert_eq!(completed.revision, 3);

    let TaskClaimOutcome::Claimed(claimed_second) = repositories
        .tasks
        .claim(TaskClaimRequest {
            board_session_id: session_id.clone(),
            task_id: Some(second.id.clone()),
            owner: owner("alice"),
            expected_revision: Some(1),
        })
        .await
        .expect("依赖完成后认领第二条")
    else {
        panic!("应认领成功");
    };
    assert_eq!(claimed_second.revision, 2);

    let listed = repositories
        .tasks
        .list(&session_id)
        .await
        .expect("列举任务");
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0].id, first.id, "按创建顺序返回");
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
async fn tools_claim_advance_and_enforce_cas_revision() {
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

    let claim = registry.get(tools::TASK_CLAIM).expect("注册 task_claim");
    let blocked_claim = claim
        .execute(
            &context,
            serde_json::json!({"id": second_id.clone(), "expected_revision": 1}),
        )
        .await
        .expect_err("依赖未完成必须拒绝认领");
    assert!(
        blocked_claim.to_string().contains("仍被阻塞"),
        "错误信息应说明被阻塞：{blocked_claim}"
    );
    let without_revision = claim
        .execute(&context, serde_json::json!({"id": first_id.clone()}))
        .await
        .expect_err("指定任务认领必须提供 expected_revision");
    assert!(without_revision.to_string().contains("expected_revision"));

    let auto_claim = claim
        .execute(&context, serde_json::json!({}))
        .await
        .expect("自动认领首个可执行任务");
    assert!(!auto_claim.is_error, "自动认领失败：{}", auto_claim.content);
    assert!(auto_claim.content.contains("revision=2"));
    let busy = claim
        .execute(&context, serde_json::json!({}))
        .await
        .expect_err("未完成任务期间再次认领应提示 busy");
    assert!(busy.to_string().contains("已有未完成任务"), "{busy}");

    let update = registry.get(tools::TASK_UPDATE).expect("注册 task_update");
    let missing_revision = update
        .execute(
            &context,
            serde_json::json!({"id": first_id.clone(), "status": "completed"}),
        )
        .await
        .expect_err("task_update 必须携带 expected_revision");
    assert!(missing_revision.to_string().contains("expected_revision"));

    let stale = update
        .execute(
            &context,
            serde_json::json!({
                "id": first_id.clone(),
                "status": "completed",
                "expected_revision": 1
            }),
        )
        .await
        .expect_err("陈旧 revision 必须冲突");
    assert!(stale.to_string().contains("版本冲突"), "{stale}");

    let finished = update
        .execute(
            &context,
            serde_json::json!({
                "id": first_id.clone(),
                "status": "completed",
                "expected_revision": 2
            }),
        )
        .await
        .expect("完成第一步");
    assert!(!finished.is_error, "完成失败：{}", finished.content);
    assert!(finished.content.contains("revision=3"));

    let claimed_second = claim
        .execute(
            &context,
            serde_json::json!({"id": second_id.clone(), "expected_revision": 1}),
        )
        .await
        .expect("依赖完成后认领第二步");
    assert!(!claimed_second.is_error);
    assert!(claimed_second.content.contains("revision=2"));

    let get = registry.get(tools::TASK_GET).expect("注册 task_get");
    let detail = get
        .execute(&context, serde_json::json!({"id": second_id.clone()}))
        .await
        .expect("执行 task_get");
    assert!(!detail.is_error);
    assert!(detail.content.contains("status: in_progress"));
    assert!(detail.content.contains("revision: 2"));
    assert!(detail.content.contains(&first_id));

    let list = registry.get(tools::TASK_LIST).expect("注册 task_list");
    let listed = list
        .execute(&context, serde_json::json!({}))
        .await
        .expect("执行 task_list");
    assert!(listed.content.contains("第一步") && listed.content.contains("第二步"));
    assert!(listed.content.contains("owner="), "列表应展示 owner");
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
        tools::TASK_CLAIM,
    ] {
        assert!(
            names.iter().any(|name| name == expected),
            "缺少工具 {expected}"
        );
    }
}
