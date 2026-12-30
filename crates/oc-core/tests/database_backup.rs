//! SQLite 一致性备份导出测试：VACUUM INTO、可重新打开与覆盖拒绝。

mod common;

use common::{setup_session, temp_root};
use oc_core::SqliteDatabase;

#[tokio::test]
async fn vacuum_into_produces_reopenable_backup_and_rejects_overwrite() {
    let root = temp_root("oc-db-backup");
    let (repositories, _session_id) = setup_session(&root).await;
    let projects = repositories
        .projects
        .list_projects()
        .await
        .expect("项目列表");
    assert_eq!(projects.len(), 1);
    let source = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("打开源库");
    let output = root.join("backup.db");
    source.backup_to(&output).await.expect("导出备份");
    assert!(output.is_file());
    let restored = SqliteDatabase::open(&output).await.expect("打开备份");
    let restored_projects = restored
        .repositories()
        .projects
        .list_projects()
        .await
        .expect("读取备份项目");
    assert_eq!(restored_projects.len(), 1);
    assert!(source.backup_to(&output).await.is_err(), "禁止覆盖已有备份");
}
