//! 运行时恢复与工具结果溢出契约测试。

mod common;

use common::{TEST_AUTH_TOKEN, in_memory_repositories, setup_session, temp_root};
use oc_core::harness::{DefaultToolResultPolicy, ToolOutput, ToolResultPolicy};
use oc_core::{CoreService, RunSnapshot};
use oc_protocol::EventKind;

#[tokio::test]
async fn recovery_terminates_incomplete_runs_and_is_idempotent() {
    let root = temp_root("opencreative-harness-recovery");
    let (repositories, session_id) = setup_session(&root).await;
    repositories
        .run_snapshots
        .save(
            RunSnapshot::new(
                "run-crash",
                &session_id,
                "turn-crash",
                "awaiting_model",
                1_000,
            )
            .with_model_calls(2, vec![]),
        )
        .await
        .expect("写入未完成快照");

    let service =
        CoreService::new(repositories.clone(), TEST_AUTH_TOKEN, "0.1.0").expect("创建服务");
    let report = service.recover_turns().await.expect("执行恢复");
    assert_eq!(report.recovered.len(), 1);
    assert_eq!(report.recovered[0].run_id, "run-crash");

    let snapshot = repositories
        .run_snapshots
        .load("run-crash")
        .await
        .expect("读取快照")
        .expect("快照存在");
    assert!(snapshot.completed);
    assert_eq!(
        snapshot.failure_reason.as_deref(),
        Some("recovered_after_crash")
    );
    let events = repositories
        .events
        .list_events(&session_id, 0, 100)
        .await
        .expect("读取事件");
    assert!(events.events.iter().any(|event| {
        event.kind == EventKind::TurnFailed
            && event
                .payload
                .get("reason")
                .and_then(serde_json::Value::as_str)
                == Some("recovered_after_crash")
    }));
    let second = service.recover_turns().await.expect("再次恢复");
    assert!(second.recovered.is_empty());
}

#[tokio::test]
async fn tool_result_policy_spills_large_output() {
    let repositories = in_memory_repositories().await;
    let policy = DefaultToolResultPolicy::new(16, Some(repositories.spills.clone()));
    let full_content = "A".repeat(200);
    let output = policy
        .apply(
            "session-1".to_owned(),
            "grep".to_owned(),
            ToolOutput {
                content: full_content.clone(),
                is_error: false,
                attachments: Vec::new(),
            },
        )
        .await
        .expect("结果治理成功");
    assert!(output.content.contains("spill:"));
    let spill_id = output
        .content
        .split("spill:")
        .nth(1)
        .and_then(|rest| rest.split(']').next())
        .expect("包含 spill 引用")
        .to_owned();
    let stored = repositories
        .spills
        .load(&spill_id)
        .await
        .expect("读取溢出")
        .expect("溢出存在");
    assert_eq!(stored, full_content);
}
