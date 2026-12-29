//! background_wait 工具测试：批量等待后台任务终态。

mod common;

use std::sync::Arc;

use common::{setup_session, temp_root};
use oc_core::harness::{
    BackgroundStartRequest, BackgroundTaskManager, BackgroundWaitTool,
    DefaultBackgroundTaskManager, HarnessSettings, NativeExecutionEnvironment, SystemClock, Tool,
    ToolContext,
};
use oc_protocol::tools;
use serde_json::json;

fn echo_command(marker: &str) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "cmd".to_owned(),
            vec!["/C".to_owned(), format!("echo {marker}")],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "/bin/sh".to_owned(),
            vec!["-c".to_owned(), format!("echo {marker}")],
        )
    }
}

#[tokio::test]
async fn background_wait_reports_terminal_and_missing_tasks() {
    let root = temp_root("oc-bg-wait");
    let (repositories, session_id) = setup_session(&root).await;
    let settings = Arc::new(HarnessSettings::default());
    let manager: Arc<dyn BackgroundTaskManager> = Arc::new(DefaultBackgroundTaskManager::new(
        repositories.background_tasks.clone(),
        settings.clone(),
        Arc::new(SystemClock),
        None,
    ));
    let (program, args) = echo_command("wait-ok");
    let started = manager
        .start(
            Arc::new(NativeExecutionEnvironment),
            BackgroundStartRequest {
                session_id: session_id.clone(),
                program,
                args,
                cwd: root.join("project"),
            },
        )
        .await
        .expect("启动后台任务");
    let tool = BackgroundWaitTool::new(manager);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let context = ToolContext::new(
        root.join("project"),
        settings,
        rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("工具上下文");
    let output = tool
        .execute(
            &context,
            json!({"ids": [started.id, "missing-id"], "wait_ms": 5000}),
        )
        .await
        .expect("批量等待");
    assert!(!output.is_error, "{}", output.content);
    assert!(output.content.contains(&started.id));
    assert!(output.content.contains("succeeded"));
    assert!(output.content.contains("missing-id | not_found"));
    assert_ne!(tool.name(), tools::BACKGROUND_OUTPUT);
}
