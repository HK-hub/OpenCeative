//! 验证 SeaORM + DDD 仓储契约：快照、溢出、Outbox 与审批持久化。

use std::fs;
use std::path::PathBuf;

use oc_core::domain::models::{
    ApprovalRecord, ApprovalResolution, RUN_SNAPSHOT_VERSION, RunSnapshot,
};
use oc_core::{ConfigScopeType, ConfigWrite, Repositories, SqliteDatabase, StoreError};
use oc_protocol::CreateSessionParams;

fn temp_root() -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "opencreative-persistence-test-{}",
        uuid::Uuid::new_v4()
    ));
    fs::create_dir_all(&root).expect("临时目录");
    root
}

async fn ready_repositories() -> (Repositories, String) {
    let root = temp_root();
    let project_dir = root.join("project");
    fs::create_dir_all(&project_dir).expect("项目目录");
    let database = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开数据库");
    let repositories = database.repositories();
    let project = repositories
        .projects
        .add_project(
            project_dir.to_string_lossy().into_owned(),
            "demo".to_owned(),
        )
        .await
        .expect("注册项目");
    let session = repositories
        .sessions
        .create_session(CreateSessionParams {
            project_id: project.id,
            title: "ddd".to_owned(),
            mode: None,
            agent_profile: None,
            cwd: None,
            additional_dirs: Vec::new(),
            worktree: None,
        })
        .await
        .expect("创建会话");
    (repositories, session.id)
}

#[tokio::test]
async fn run_snapshots_spills_and_outbox_roundtrip_through_repositories() {
    let (repos, _session_id) = ready_repositories().await;

    let snapshot = RunSnapshot::new("run-1", "session-1", "turn-1", "awaiting_model", 1_000)
        .with_model_calls(2, vec![]);
    repos
        .run_snapshots
        .save(snapshot.clone())
        .await
        .expect("保存快照");
    let loaded = repos
        .run_snapshots
        .load("run-1")
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert_eq!(loaded.phase, "awaiting_model");
    assert_eq!(loaded.model_calls, 2);
    assert!(!loaded.completed);
    assert_eq!(
        repos
            .run_snapshots
            .list_incomplete()
            .await
            .expect("未完成列表")
            .len(),
        1
    );

    repos
        .run_snapshots
        .save(snapshot.clone().finish(Some("cancelled".to_owned()), 2_000))
        .await
        .expect("更新为终态");
    let finished = repos
        .run_snapshots
        .load("run-1")
        .await
        .expect("读取终态快照")
        .expect("快照存在");
    assert!(finished.completed);
    assert_eq!(finished.failure_reason.as_deref(), Some("cancelled"));
    assert!(
        repos
            .run_snapshots
            .list_incomplete()
            .await
            .expect("未完成列表")
            .is_empty()
    );

    let mut snapshot_value = serde_json::to_value(&snapshot).expect("序列化快照");
    snapshot_value
        .as_object_mut()
        .expect("快照对象")
        .remove("pending_tool_calls");
    assert!(
        serde_json::from_value::<RunSnapshot>(snapshot_value).is_err(),
        "缺少字段的旧快照格式必须拒绝"
    );

    let unsupported = RunSnapshot {
        version: RUN_SNAPSHOT_VERSION + 1,
        ..snapshot
    };
    assert!(matches!(
        repos.run_snapshots.save(unsupported).await,
        Err(StoreError::UnsupportedSnapshotVersion { .. })
    ));

    let spill = repos
        .spills
        .save(Some("session-1"), "grep", "完整输出内容".repeat(50))
        .await
        .expect("保存溢出内容");
    assert!(spill.chars > 100);
    let loaded_spill = repos
        .spills
        .load(&spill.id)
        .await
        .expect("读取溢出内容")
        .expect("溢出内容存在");
    assert!(loaded_spill.starts_with("完整输出内容"));

    repos
        .configs
        .set_value(ConfigWrite {
            config_key: "harness.auto_compact".to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: serde_json::json!(false),
            expected_version: None,
            actor: "persistence-test".to_owned(),
            reason: Some("验证 outbox".to_owned()),
        })
        .await
        .expect("写入配置");
    let pending = repos.outbox.list_due(0, 10).await.expect("查询 outbox");
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].topic, "config.changed");
    assert_eq!(pending[0].payload["config_key"], "harness.auto_compact");
    assert_eq!(pending[0].payload["value"], false);
    assert_eq!(pending[0].attempts, 0);
    assert_eq!(pending[0].available_at_ms, 0);
    assert!(pending[0].last_error.is_none());
    assert!(pending[0].dispatched_at_ms.is_none());
    assert!(pending[0].dead_at_ms.is_none());
    repos
        .outbox
        .mark_dispatched(pending[0].id, 1_000)
        .await
        .expect("标记已投递");
    assert!(
        repos
            .outbox
            .list_due(1_000, 10)
            .await
            .expect("重查 outbox")
            .is_empty()
    );
    let dispatched = repos
        .outbox
        .get(pending[0].id)
        .await
        .expect("读取 outbox")
        .expect("outbox 记录存在");
    assert_eq!(dispatched.dispatched_at_ms, Some(1_000));
    assert!(dispatched.dead_at_ms.is_none());
}

#[tokio::test]
async fn approval_repository_enforces_session_decision_and_expiry() {
    let (repos, session_id) = ready_repositories().await;

    let record = |id: &str, expires_at_ms: Option<u64>| ApprovalRecord {
        id: id.to_owned(),
        session_id: session_id.clone(),
        origin_session_id: None,
        origin_label: None,
        run_id: Some("run-1".to_owned()),
        turn_id: Some("turn-1".to_owned()),
        tool_call_id: "call-1".to_owned(),
        tool_name: Some("write_file".to_owned()),
        call_index: Some(0),
        arguments_digest: Some("digest".to_owned()),
        risk: "中".to_owned(),
        summary: "写入文件".to_owned(),
        expires_at_ms,
        decision: None,
        created_at_ms: 1_000,
    };

    repos
        .approvals
        .create_pending(record("approval-1", Some(2_000)))
        .await
        .expect("创建待审批");
    assert_eq!(
        repos
            .approvals
            .list_pending(&session_id)
            .await
            .expect("待审批列表")
            .len(),
        1
    );
    assert_eq!(
        repos
            .approvals
            .resolve("other-session", "approval-1", "allow", 1_500)
            .await
            .expect("错误会话解析"),
        ApprovalResolution::NotFound
    );
    assert_eq!(
        repos
            .approvals
            .resolve(&session_id, "approval-1", "allow", 1_500)
            .await
            .expect("正确解析"),
        ApprovalResolution::Resolved
    );
    assert_eq!(
        repos
            .approvals
            .resolve(&session_id, "approval-1", "deny", 1_500)
            .await
            .expect("重复解析"),
        ApprovalResolution::AlreadyResolved
    );

    repos
        .approvals
        .create_pending(record("approval-2", Some(1_200)))
        .await
        .expect("创建过期审批");
    assert_eq!(
        repos
            .approvals
            .resolve(&session_id, "approval-2", "allow", 1_500)
            .await
            .expect("过期解析"),
        ApprovalResolution::Expired
    );

    repos
        .approvals
        .create_pending(record("approval-3", Some(1_100)))
        .await
        .expect("创建待清理审批");
    let expired = repos
        .approvals
        .expire_pending(1_500)
        .await
        .expect("批量过期");
    assert_eq!(expired, vec!["approval-3".to_owned()]);
    assert!(
        repos
            .approvals
            .list_pending(&session_id)
            .await
            .expect("清理后列表")
            .is_empty()
    );
}
