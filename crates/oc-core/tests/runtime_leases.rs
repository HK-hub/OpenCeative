//! 运行时租约仓储与 worker 租约守卫测试：互斥、续约、过期接管与释放。

mod common;

use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::domain::error::StoreError;
use oc_core::domain::repositories::RuntimeLeaseRepository;
use oc_core::harness::clock::SystemClock;
use oc_core::harness::lease::WorkerLease;

#[tokio::test]
async fn lease_acquire_conflict_renew_takeover_and_release() {
    let root = temp_root("oc-runtime-lease");
    let (repositories, _session_id) = setup_session(&root).await;
    let repo = repos(&repositories);
    let first = repo
        .acquire("worker.cron", "owner-a", 1_000, 100)
        .await
        .expect("首次获取");
    assert_eq!(first.fence, 1);
    assert_eq!(first.expires_at_ms, 1_100);
    let conflict = repo.acquire("worker.cron", "owner-b", 1_000, 200).await;
    assert!(matches!(conflict, Err(StoreError::LeaseConflict { .. })));
    assert!(
        !repo
            .renew("worker.cron", "owner-a", 99, 1_000, 300)
            .await
            .expect("错误 fence")
    );
    assert!(
        repo.renew("worker.cron", "owner-a", 1, 1_000, 300)
            .await
            .expect("续约")
    );
    let taken = repo
        .acquire("worker.cron", "owner-b", 1_000, 1_500)
        .await
        .expect("过期接管");
    assert_eq!(taken.fence, 2);
    assert!(
        !repo
            .renew("worker.cron", "owner-a", 1, 1_000, 1_600)
            .await
            .expect("旧持有者续约")
    );
    assert!(
        repo.release("worker.cron", "owner-b", 2)
            .await
            .expect("释放")
    );
    assert!(repo.get("worker.cron").await.expect("读取").is_none());
}

#[tokio::test]
async fn worker_lease_guard_rejects_second_holder_and_releases() {
    let root = temp_root("oc-worker-lease");
    let (repositories, _session_id) = setup_session(&root).await;
    let repo = repos(&repositories);
    let clock: Arc<dyn oc_core::harness::Clock> = Arc::new(SystemClock);
    let first = WorkerLease::new(
        Arc::clone(&repo),
        "worker.outbox",
        "process-a",
        30_000,
        Arc::clone(&clock),
    );
    let second = WorkerLease::new(
        Arc::clone(&repo),
        "worker.outbox",
        "process-b",
        30_000,
        clock,
    );
    let guard = first.try_acquire().await.expect("获取").expect("租约可用");
    assert!(second.try_acquire().await.expect("查询").is_none());
    assert!(guard.renew().await.expect("续约"));
    guard.release().await;
    assert!(second.try_acquire().await.expect("接管").is_some());
}

fn repos(repositories: &oc_core::Repositories) -> Arc<dyn RuntimeLeaseRepository> {
    Arc::clone(&repositories.runtime_leases)
}
