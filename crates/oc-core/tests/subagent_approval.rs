//! 子代理审批镜像测试：子代理审批冒泡到父会话并携带 origin 元数据。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::harness_support::{final_response, tool_response};
use common::team_approval_support::wait_for_broker_pending;
use common::{setup_session, temp_root};
use oc_core::Repositories;
use oc_core::domain::models::ApprovalRecord;
use oc_core::harness::approval::{ApprovalBroker, ApprovalError, ApprovalGateway, ApprovalPrompt};
use oc_core::harness::{
    ChatProvider, Harness, HarnessSettings, MockProvider, StateMachineAgentLoop,
};
use oc_protocol::{ApprovalDecision, tools};
use tokio::sync::watch;

async fn wait_for_child_approval(repositories: &Repositories, session_id: &str) -> ApprovalRecord {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let pending = repositories
            .approvals
            .list_pending(session_id)
            .await
            .expect("查询待审批记录");
        if let Some(record) = pending
            .into_iter()
            .find(|record| record.origin_session_id.is_some())
        {
            return record;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待子代理冒泡审批超时：{session_id}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

struct AutoAllowSubagent {
    inner: Arc<ApprovalBroker>,
}

impl ApprovalGateway for AutoAllowSubagent {
    fn request_approval(
        &self,
        prompt: ApprovalPrompt,
        cancel: watch::Receiver<bool>,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<ApprovalDecision, ApprovalError>> + Send + '_>,
    > {
        if prompt.tool_name == tools::SUBAGENT {
            return Box::pin(async { Ok(ApprovalDecision::Allow) });
        }
        self.inner.request_approval(prompt, cancel)
    }
}

#[tokio::test]
async fn subagent_approval_bubbles_to_parent_with_origin_metadata() {
    let root = temp_root("oc-subagent-approval");
    let (repositories, parent_session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&parent_session_id, "client-1")
        .await
        .expect("认领 controller");
    let epoch = claim
        .controller
        .expect("claim 必须返回 controller 租约")
        .lease_epoch;
    let provider = Arc::new(MockProvider::new(vec![
        tool_response(
            "call-spawn",
            tools::SUBAGENT,
            r#"{"description":"写文件","prompt":"请写入 approved.txt"}"#,
        ),
        tool_response(
            "call-write",
            tools::WRITE_FILE,
            r#"{"path":"approved.txt","content":"approved"}"#,
        ),
        final_response("子代理写入完成"),
        final_response("父代理完成"),
    ]));
    let broker = Arc::new(ApprovalBroker::new());
    let approvals: Arc<dyn ApprovalGateway> = Arc::new(AutoAllowSubagent {
        inner: Arc::clone(&broker),
    });
    let harness = Harness::new(
        &repositories,
        provider as Arc<dyn ChatProvider>,
        HarnessSettings::default(),
        approvals,
    )
    .expect("装配 Harness");
    let driver = Arc::new(StateMachineAgentLoop::from_harness(&harness));
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let turn_session = parent_session_id.clone();
    let handle = tokio::spawn(async move {
        driver
            .run_turn(&turn_session, "派子代理写文件".to_owned(), rx)
            .await
    });

    let pending = wait_for_child_approval(&repositories, &parent_session_id).await;
    assert_eq!(pending.session_id, parent_session_id);
    let sessions = repositories
        .sessions
        .list_sessions()
        .await
        .expect("列出会话");
    let child = sessions
        .iter()
        .find(|session| session.parent_session_id.as_deref() == Some(parent_session_id.as_str()))
        .cloned()
        .unwrap_or_else(|| {
            panic!(
                "子代理会话应存在：pending tool={:?} origin={:?} sessions={:?}",
                pending.tool_name,
                pending.origin_session_id,
                sessions
                    .iter()
                    .map(|s| (&s.id, &s.parent_session_id))
                    .collect::<Vec<_>>()
            )
        });
    assert_eq!(
        pending.origin_session_id.as_deref(),
        Some(child.id.as_str())
    );
    assert_eq!(
        pending.origin_label.as_deref(),
        Some("子代理：general-purpose")
    );
    assert!(
        pending.summary.contains("子代理：general-purpose"),
        "审批摘要应展示子代理来源：{}",
        pending.summary
    );
    assert!(
        repositories
            .approvals
            .list_pending(&child.id)
            .await
            .expect("查询子会话审批")
            .is_empty(),
        "冒泡后审批不应残留在子代理会话"
    );
    wait_for_broker_pending(&broker, &parent_session_id, &pending.id, epoch).await;
    assert!(
        broker.resolve(
            &parent_session_id,
            &pending.id,
            epoch,
            ApprovalDecision::Allow
        ),
        "父会话 controller 应能批准冒泡审批"
    );
    let result = handle
        .await
        .expect("turn 任务不应 panic")
        .expect("turn 应完成");
    assert_eq!(result.final_response, "父代理完成");
    assert_eq!(
        std::fs::read_to_string(root.join("project").join("approved.txt"))
            .expect("读取批准写入的文件"),
        "approved"
    );
}
