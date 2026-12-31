//! s18 Worktree 工具与装配测试：参数/输出/错误映射、Harness 注册与默认策略。

mod common;

use std::sync::Arc;

use common::subagent_support::tool_context;
use common::worktree_support::{create_task, setup_worktree_case, task_snapshot};
use oc_core::SqliteDatabase;
use oc_core::harness::tools::{CreateWorktreeTool, KeepWorktreeTool, RemoveWorktreeTool};
use oc_core::harness::worktree::{WorktreeSettings, WorktreeStatus};
use oc_core::harness::{
    AutoApprovalGateway, Harness, HarnessSettings, MockProvider, PolicyAction, PolicyEvaluator,
    PolicyInput, PolicyScope, RulePolicyEvaluator, Tool, default_code_rules,
};
use oc_protocol::{ApprovalDecision, ApprovalRisk, tools};
use serde_json::json;

#[tokio::test]
async fn worktree_tools_map_manager_outcomes() {
    let case = setup_worktree_case("oc-wt-tools").await;
    let task = create_task(&case, "工具任务").await;
    let context = tool_context(
        &case.root,
        Some(&case.lead_session_id),
        Arc::new(HarnessSettings::default()),
    )
    .0;
    let create = CreateWorktreeTool::new(&case.manager);
    let keep = KeepWorktreeTool::new(&case.manager);
    let remove = RemoveWorktreeTool::new(&case.manager);

    let created = create
        .execute(&context, json!({"name": "feat-x", "task_id": task.id}))
        .await
        .expect("创建 worktree");
    assert!(!created.is_error, "{}", created.content);
    assert!(created.content.contains("name=feat-x"));
    assert!(created.content.contains("branch=oc-wt/feat-x"));
    assert!(created.content.contains("已绑定任务"));
    let bound = task_snapshot(&case.repositories, &case.lead_session_id, &task.id).await;
    assert_eq!(bound.worktree.as_deref(), Some("feat-x"));

    let kept = keep
        .execute(&context, json!({"name": "feat-x"}))
        .await
        .expect("保留 worktree");
    assert!(kept.content.contains("status=kept"));

    let invalid = create
        .execute(&context, json!({"name": "../escape"}))
        .await
        .expect_err("非法名称必须拒绝");
    assert!(invalid.to_string().contains("名称无效"), "{invalid}");

    case.git.set_changes(1, 0);
    let dirty = remove
        .execute(&context, json!({"name": "feat-x"}))
        .await
        .expect_err("脏工作区默认应拒绝");
    assert!(
        dirty.to_string().contains("discard_changes=true"),
        "{dirty}"
    );

    let removed = remove
        .execute(&context, json!({"name": "feat-x", "discard_changes": true}))
        .await
        .expect("强制删除");
    assert!(removed.content.contains("已移除 worktree"));
    let cleared = task_snapshot(&case.repositories, &case.lead_session_id, &task.id).await;
    assert!(cleared.worktree.is_none());
    let repo_root = case.project_dir.to_string_lossy().into_owned();
    let record = case
        .repositories
        .worktrees
        .get(&repo_root, "feat-x")
        .await
        .expect("查询注册表")
        .expect("记录存在");
    assert_eq!(record.status, WorktreeStatus::Removed);
}

#[tokio::test]
async fn harness_registers_worktree_tools_and_default_policy() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let harness = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        HarnessSettings::default(),
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    for name in [
        tools::CREATE_WORKTREE,
        tools::REMOVE_WORKTREE,
        tools::KEEP_WORKTREE,
    ] {
        assert!(
            harness.tools.get(name).is_some(),
            "默认配置应注册 worktree 工具 {name}"
        );
    }
    let evaluator = RulePolicyEvaluator::new(default_code_rules());
    let scope = PolicyScope::default();
    for (tool, risk, expected) in [
        (
            tools::CREATE_WORKTREE,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
        (
            tools::REMOVE_WORKTREE,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
        (tools::KEEP_WORKTREE, ApprovalRisk::Low, PolicyAction::Allow),
    ] {
        let decision = evaluator.evaluate(&PolicyInput::new(
            tool,
            risk,
            json!({}),
            std::path::PathBuf::from("."),
            scope.clone(),
        ));
        assert_eq!(decision.action, expected, "工具 {tool} 默认动作不符");
    }
}

#[tokio::test]
async fn disabling_worktree_skips_tool_registration() {
    let repositories = SqliteDatabase::open_in_memory()
        .await
        .expect("内存库")
        .repositories();
    let settings = HarnessSettings {
        worktree: WorktreeSettings {
            enabled: false,
            ..WorktreeSettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = Harness::new(
        &repositories,
        Arc::new(MockProvider::new(Vec::new())),
        settings,
        Arc::new(AutoApprovalGateway::new(ApprovalDecision::Allow)),
    )
    .expect("装配 Harness");
    for name in [
        tools::CREATE_WORKTREE,
        tools::REMOVE_WORKTREE,
        tools::KEEP_WORKTREE,
    ] {
        assert!(harness.tools.get(name).is_none(), "禁用后不应注册 {name}");
    }
}
