//! Worktree P2：合并且无改动时自动清理。

mod common;

use common::worktree_support::{create_worktree, setup_worktree_case};
use oc_core::harness::worktree::{CleanupWorktreesRequest, MergeWorktreeRequest};

#[tokio::test]
async fn worktree_merge_and_cleanup_use_git_ports() {
    let case = setup_worktree_case("oc-p2-worktree").await;
    create_worktree(&case, "feat", None).await;
    let merged = case
        .manager
        .merge(MergeWorktreeRequest {
            cwd: case.project_dir.clone(),
            name: "feat".to_owned(),
        })
        .await
        .expect("合并 worktree");
    assert!(merged.merged);
    assert_eq!(merged.record.name, "feat");
    assert!(merged.commit.is_some());

    let cleanup = case
        .manager
        .cleanup(CleanupWorktreesRequest {
            cwd: case.project_dir.clone(),
        })
        .await
        .expect("清理 worktree");
    assert_eq!(cleanup.removed, vec!["feat".to_owned()]);
    assert!(cleanup.skipped.is_empty());
}
