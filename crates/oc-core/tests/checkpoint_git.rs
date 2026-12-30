//! 检查点工作区后端与时间线血统测试：隔离 Git 快照、预算、恢复精确性与压缩可见性。

mod common;

use std::fs;

use common::{setup_session, temp_root};
use oc_core::domain::models::MessageDraft;
use oc_core::harness::checkpoint::{
    GitShadowWorkspaceSnapshotBackend, RestorePolicy, SnapshotPolicy, WorkspaceSnapshotBackend,
};
use oc_protocol::{Compaction, MessageRole};

fn policy() -> SnapshotPolicy {
    SnapshotPolicy {
        include_ignored_files: false,
        exclude_globs: vec![
            ".git/**".to_owned(),
            ".opencreative/**".to_owned(),
            "**/node_modules/**".to_owned(),
            "excluded/**".to_owned(),
        ],
        max_files: 100,
        max_file_bytes: 1024 * 1024,
        max_total_bytes: 16 * 1024 * 1024,
        operation_timeout_ms: 30_000,
    }
}

#[tokio::test]
async fn git_shadow_capture_and_restore_handle_ignored_excluded_binary_and_hidden_files() {
    let root = temp_root("oc-checkpoint-git");
    let workspace = root.join("workspace");
    fs::create_dir_all(workspace.join("node_modules")).expect("目录");
    fs::create_dir_all(workspace.join("excluded")).expect("目录");
    fs::write(workspace.join("hello.txt"), "v1").expect("写文件");
    fs::write(workspace.join(".hidden"), "hidden").expect("写隐藏文件");
    fs::write(workspace.join(".gitignore"), "*.log\n").expect("写 gitignore");
    fs::write(workspace.join("ignored.log"), "log").expect("写忽略文件");
    fs::write(workspace.join("node_modules/pkg.js"), "x").expect("写依赖");
    fs::write(workspace.join("excluded/secret.txt"), "secret").expect("写排除");
    fs::write(workspace.join("binary.bin"), [0_u8, 1, 2, 255]).expect("写二进制");
    let backend = GitShadowWorkspaceSnapshotBackend::new(root.join("appdata"));
    let snapshot = backend.capture(&workspace, &policy()).await.expect("快照");
    assert_eq!(
        snapshot.file_count, 4,
        "仅应包含未忽略/未排除文件与隐藏文件"
    );
    fs::write(workspace.join("hello.txt"), "v2").expect("修改");
    fs::remove_file(workspace.join(".hidden")).expect("删除");
    fs::write(workspace.join("new.txt"), "new").expect("新增");
    fs::write(workspace.join("ignored.log"), "changed").expect("修改忽略文件");
    let target = snapshot.reference;
    let restore_policy = RestorePolicy {
        include_ignored_files: false,
        exclude_globs: policy().exclude_globs,
        operation_timeout_ms: 30_000,
    };
    let report = backend
        .restore(&workspace, &target, &restore_policy)
        .await
        .expect("恢复");
    assert_eq!(report.changed.len(), 2, "hello 与 .hidden 被恢复");
    assert_eq!(report.deleted, vec!["new.txt"]);
    assert!(report.skipped.is_empty());
    assert_eq!(
        fs::read_to_string(workspace.join("hello.txt")).expect("读取"),
        "v1"
    );
    assert_eq!(
        fs::read_to_string(workspace.join(".hidden")).expect("读取"),
        "hidden"
    );
    assert_eq!(
        fs::read_to_string(workspace.join("ignored.log")).expect("读取"),
        "changed",
        "忽略文件不在快照范围，不应被恢复影响"
    );
    assert_eq!(
        fs::read(workspace.join("binary.bin")).expect("读取二进制"),
        vec![0, 1, 2, 255]
    );
    assert!(!workspace.join("new.txt").exists());
}

#[tokio::test]
async fn git_shadow_rejects_too_broad_workspace_and_enforces_file_budget() {
    let root = temp_root("oc-checkpoint-budget");
    let workspace = root.join("workspace");
    fs::create_dir_all(&workspace).expect("目录");
    fs::write(workspace.join("a.txt"), "a").expect("写 a");
    fs::write(workspace.join("b.txt"), "b").expect("写 b");
    let appdata = workspace.join("appdata");
    let broad_backend = GitShadowWorkspaceSnapshotBackend::new(appdata);
    assert!(
        broad_backend.capture(&workspace, &policy()).await.is_err(),
        "包含应用数据目录的工作区必须拒绝"
    );
    let backend = GitShadowWorkspaceSnapshotBackend::new(root.join("appdata-ok"));
    let mut limited = policy();
    limited.max_files = 1;
    assert!(
        backend.capture(&workspace, &limited).await.is_err(),
        "超过 max_files 必须中止快照"
    );
}

#[tokio::test]
async fn timeline_rewind_hides_branch_and_filters_stale_compaction_lineage() {
    let root = temp_root("oc-checkpoint-lineage");
    let (repositories, session_id) = setup_session(&root).await;
    let m1 = repositories
        .messages
        .append_message(MessageDraft::text(
            session_id.clone(),
            MessageRole::User,
            "u1",
        ))
        .await
        .expect("m1");
    let m2 = repositories
        .messages
        .append_message(MessageDraft::text(
            session_id.clone(),
            MessageRole::Assistant,
            "a1",
        ))
        .await
        .expect("m2");
    repositories
        .compactions
        .append_compaction(
            &session_id,
            Compaction {
                summary: "摘要".to_owned(),
                first_kept_message_id: Some(m2.id.clone()),
                tokens_before: 10,
                system_snapshot: None,
            },
        )
        .await
        .expect("压缩");
    assert!(
        repositories
            .compactions
            .latest_for_head(&session_id, Some(&m2.id))
            .await
            .expect("读取")
            .is_some()
    );
    repositories
        .messages
        .set_active_head(&session_id, Some(&m1.id), 10)
        .await
        .expect("回退");
    assert_eq!(
        repositories
            .messages
            .list_messages(&session_id)
            .await
            .expect("活动链")
            .len(),
        1
    );
    assert!(
        repositories
            .compactions
            .latest_for_head(&session_id, Some(&m1.id))
            .await
            .expect("读取")
            .is_none(),
        "回退后旧摘要不可见"
    );
    let m3 = repositories
        .messages
        .append_message(MessageDraft::text(
            session_id.clone(),
            MessageRole::User,
            "u2",
        ))
        .await
        .expect("m3");
    assert_eq!(m3.parent_id.as_deref(), Some(m1.id.as_str()));
    repositories
        .messages
        .set_active_head(&session_id, Some(&m2.id), 20)
        .await
        .expect("redo");
    assert!(
        repositories
            .compactions
            .latest_for_head(&session_id, Some(&m2.id))
            .await
            .expect("读取")
            .is_some(),
        "redo 后摘要重新可见"
    );
}
