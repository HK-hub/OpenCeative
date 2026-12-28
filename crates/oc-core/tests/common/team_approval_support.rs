//! team 审批冒泡测试夹具：真实 Harness + ApprovalBroker + controller 租约与等待辅助。

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use oc_core::Repositories;
use oc_core::domain::models::ApprovalRecord;
use oc_core::harness::approval::{ApprovalBroker, ApprovalGateway};
use oc_core::harness::team::{TeamMember, TeamMemberStatus, TeamSettings, TeamSpawnRequest};
use oc_core::harness::{ChatProvider, ChatResponse, Harness};
use oc_protocol::{Event, EventKind};

use super::subagent_support::{RoutingProvider, wait_until};
use super::team_support::settings_with;
use super::{setup_session, temp_root};

pub const APPROVAL_ALLOW: &str = "allow";
pub const APPROVAL_DENY: &str = "deny";
pub const ORIGIN_SESSION_ID: &str = "origin_session_id";
pub const ORIGIN_LABEL: &str = "origin_label";
pub const APPROVAL_ID: &str = "approval_id";
pub const DECISION: &str = "decision";
pub const STATUS: &str = "status";
pub const STATUS_REJECTED: &str = "rejected";
pub const CLIENT_ID: &str = "client-1";

/// 绑定真实 SQLite、ApprovalBroker、lead controller 与 Harness 的审批测试场景。
pub struct ApprovalCase {
    pub root: PathBuf,
    pub repositories: Repositories,
    pub lead_session_id: String,
    pub epoch: u64,
    pub broker: Arc<ApprovalBroker>,
    pub harness: Harness,
}

/// 创建已认领 lead controller 的审批冒泡场景。
pub async fn setup_approval_case(
    prefix: &str,
    bubbling: bool,
    routes: Vec<(&str, ChatResponse)>,
) -> ApprovalCase {
    let root = temp_root(prefix);
    let (repositories, lead_session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&lead_session_id, CLIENT_ID)
        .await
        .expect("认领 lead controller");
    let epoch = claim
        .controller
        .expect("claim 必须返回 controller 租约")
        .lease_epoch;
    let provider = Arc::new(RoutingProvider::new(routes));
    let provider_dyn: Arc<dyn ChatProvider> = provider;
    let broker = Arc::new(ApprovalBroker::new());
    let approvals: Arc<dyn ApprovalGateway> = broker.clone();
    let settings = settings_with(TeamSettings {
        permission_bubbling: bubbling,
        ..TeamSettings::default()
    });
    let harness =
        Harness::new(&repositories, provider_dyn, settings, approvals).expect("装配 Harness");
    ApprovalCase {
        root,
        repositories,
        lead_session_id,
        epoch,
        broker,
        harness,
    }
}

/// 在场景 lead 下创建名为 alice 的 teammate。
pub async fn spawn_alice(case: &ApprovalCase, prompt: &str) -> TeamMember {
    case.harness
        .team
        .spawn(TeamSpawnRequest {
            lead_session_id: case.lead_session_id.clone(),
            name: "alice".to_owned(),
            role: "backend".to_owned(),
            prompt: prompt.to_owned(),
        })
        .await
        .expect("创建 teammate")
}

/// 等待指定会话出现第一条待审批记录。
pub async fn wait_for_pending(repositories: &Repositories, session_id: &str) -> ApprovalRecord {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let pending = repositories
            .approvals
            .list_pending(session_id)
            .await
            .expect("查询待审批记录");
        if let Some(record) = pending.into_iter().next() {
            return record;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待待审批记录超时：{session_id}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// 等待执行器把审批登记到 broker；数据库记录会先于 broker 登记落盘。
pub async fn wait_for_broker_pending(
    broker: &ApprovalBroker,
    session_id: &str,
    approval_id: &str,
    epoch: u64,
) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        if broker.can_resolve(session_id, approval_id, epoch) {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待 broker 登记审批超时：{approval_id}"
        );
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
}

/// 等待指定会话出现满足条件的某类事件。
pub async fn wait_for_event(
    repositories: &Repositories,
    session_id: &str,
    kind: EventKind,
    predicate: impl Fn(&Event) -> bool,
) -> Event {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let page = repositories
            .events
            .list_events(session_id, 0, 200)
            .await
            .expect("读取会话事件");
        if let Some(event) = page
            .events
            .into_iter()
            .find(|event| event.kind == kind && predicate(event))
        {
            return event;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "等待事件超时：session={session_id} kind={kind:?}"
        );
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

/// 等待 teammate 完成当前 turn 并回到 Idle。
pub async fn wait_for_member_idle(case: &ApprovalCase, session_id: &str) {
    let repositories = case.repositories.clone();
    let lead_session_id = case.lead_session_id.clone();
    let session_id = session_id.to_owned();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let lead_session_id = lead_session_id.clone();
        let session_id = session_id.clone();
        async move {
            repositories
                .team
                .list_members(&lead_session_id)
                .await
                .map(|members| {
                    members.iter().any(|member| {
                        member.session_id == session_id && member.status == TeamMemberStatus::Idle
                    })
                })
                .unwrap_or(false)
        }
    })
    .await;
}

/// 等待文件内容变为期望值。
pub async fn wait_for_file(path: PathBuf, expected: &'static str) {
    wait_until(5_000, || {
        let path = path.clone();
        async move {
            std::fs::read_to_string(path)
                .map(|content| content == expected)
                .unwrap_or(false)
        }
    })
    .await;
}

/// 关闭场景团队并等待全部 teammate worker 停止。
pub async fn shutdown_team(case: &ApprovalCase) {
    let _ = case
        .harness
        .team
        .shutdown_team(&case.lead_session_id)
        .await
        .expect("关闭团队");
    let repositories = case.repositories.clone();
    let lead_session_id = case.lead_session_id.clone();
    wait_until(5_000, || {
        let repositories = repositories.clone();
        let lead_session_id = lead_session_id.clone();
        async move {
            repositories
                .team
                .list_members(&lead_session_id)
                .await
                .map(|members| members.iter().all(|member| !member.status.is_active()))
                .unwrap_or(false)
        }
    })
    .await;
}

/// 构造按 approval_id 过滤事件的谓词。
pub fn approval_event_matches<'a>(approval_id: &'a str) -> impl Fn(&Event) -> bool + 'a {
    move |event| {
        event
            .payload
            .get(APPROVAL_ID)
            .and_then(serde_json::Value::as_str)
            == Some(approval_id)
    }
}
