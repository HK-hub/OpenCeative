//! 会话 Inbox 集成测试：入队幂等、编辑/重排/取消/steer、空闲顺序与重启恢复。

mod common;

use std::sync::Arc;

use common::goal_support::{call_rpc, claim};
use common::harness_support::final_response;
use common::subagent_support::{RoutingProvider, wait_until};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::config_system::KEY_INBOX_MAX_PENDING_ITEMS;
use oc_core::domain::repositories::{InboxDelivery, InboxEnqueue, InboxPriority};
use oc_core::harness::MockProvider;
use oc_core::{ConfigScopeType, ConfigWrite, CoreService};
use oc_protocol::{
    InboxCancelParams, InboxCancelResult, InboxDelivery as DtoDelivery, InboxEditParams,
    InboxEditResult, InboxEnqueueParams, InboxEnqueueResult, InboxListParams, InboxListResult,
    InboxReorderParams, InboxReorderResult, InboxSteerParams, InboxSteerResult, JsonRpcErrorCode,
    methods,
};

fn enqueue_params(
    session_id: &str,
    epoch: u64,
    content: &str,
    delivery: DtoDelivery,
    request_id: Option<&str>,
) -> InboxEnqueueParams {
    InboxEnqueueParams {
        session_id: session_id.to_owned(),
        client_id: "client-a".to_owned(),
        lease_epoch: epoch,
        content: content.to_owned(),
        attachments: Vec::new(),
        delivery,
        client_request_id: request_id.map(str::to_owned),
    }
}

async fn enqueue(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    params: InboxEnqueueParams,
) -> InboxEnqueueResult {
    let response = call_rpc(
        service,
        state,
        id,
        methods::SESSION_INBOX_ENQUEUE,
        serde_json::to_value(params).expect("参数"),
    )
    .await;
    assert!(response.error.is_none(), "入队失败：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析")
}

async fn list(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    session_id: &str,
) -> InboxListResult {
    let response = call_rpc(
        service,
        state,
        id,
        methods::SESSION_INBOX_LIST,
        serde_json::to_value(InboxListParams {
            session_id: session_id.to_owned(),
        })
        .expect("参数"),
    )
    .await;
    assert!(response.error.is_none(), "列表失败：{:?}", response.error);
    serde_json::from_value(response.result.expect("结果")).expect("解析")
}

#[tokio::test]
async fn inbox_enqueue_is_idempotent_and_mutations_follow_state_rules() {
    let root = temp_root("oc-inbox-crud");
    let (repositories, session_id) = setup_session(&root).await;
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::new(MockProvider::new(Vec::new())),
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    let epoch = claim(&repositories, &session_id, "client-a").await;
    let first = repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "消息 A".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: Some("req-A".to_owned()),
            place_front: false,
            max_pending: None,
            now_ms: 1,
        })
        .await
        .expect("插入 A");
    let duplicate = enqueue(
        &service,
        &mut state,
        1,
        enqueue_params(
            &session_id,
            epoch,
            "不同内容",
            DtoDelivery::Steer,
            Some("req-A"),
        ),
    )
    .await;
    assert_eq!(duplicate.item.id, first.item.id);
    assert_eq!(duplicate.item.content, "消息 A");
    assert_eq!(duplicate.item.delivery, DtoDelivery::Queue);
    let second = repositories
        .inbox
        .enqueue(InboxEnqueue {
            session_id: session_id.clone(),
            content: "消息 B".to_owned(),
            attachments: Vec::new(),
            delivery: InboxDelivery::Queue,
            priority: InboxPriority::Normal,
            client_request_id: None,
            place_front: false,
            max_pending: None,
            now_ms: 2,
        })
        .await
        .expect("插入 B");
    assert_eq!(second.item.seq, 2);
    let reordered = call_rpc(
        &service,
        &mut state,
        4,
        methods::SESSION_INBOX_REORDER,
        serde_json::to_value(InboxReorderParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_ids: vec![second.item.id.clone(), first.item.id.clone()],
        })
        .expect("参数"),
    )
    .await;
    let reordered: InboxReorderResult =
        serde_json::from_value(reordered.result.expect("结果")).expect("解析");
    assert_eq!(
        reordered
            .items
            .iter()
            .map(|item| item.id.as_str())
            .collect::<Vec<_>>(),
        vec![second.item.id.as_str(), first.item.id.as_str()]
    );
    assert_eq!(reordered.items[0].position, 0);
    assert_eq!(reordered.items[1].position, 1);
    let edited = call_rpc(
        &service,
        &mut state,
        5,
        methods::SESSION_INBOX_EDIT,
        serde_json::to_value(InboxEditParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: first.item.id.clone(),
            content: "消息 A2".to_owned(),
            attachments: None,
        })
        .expect("参数"),
    )
    .await;
    let edited: InboxEditResult =
        serde_json::from_value(edited.result.expect("结果")).expect("解析");
    assert_eq!(edited.item.content, "消息 A2");
    assert_eq!(edited.item.delivery, DtoDelivery::Queue);
    let cancelled = call_rpc(
        &service,
        &mut state,
        7,
        methods::SESSION_INBOX_CANCEL,
        serde_json::to_value(InboxCancelParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: second.item.id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let cancelled: InboxCancelResult =
        serde_json::from_value(cancelled.result.expect("结果")).expect("解析");
    assert_eq!(cancelled.item.status, oc_protocol::InboxStatus::Cancelled);
    let duplicate_cancel = call_rpc(
        &service,
        &mut state,
        8,
        methods::SESSION_INBOX_CANCEL,
        serde_json::to_value(InboxCancelParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: second.item.id.clone(),
        })
        .expect("参数"),
    )
    .await;
    assert!(duplicate_cancel.error.is_none(), "重复取消应幂等");
    let edit_cancelled = call_rpc(
        &service,
        &mut state,
        9,
        methods::SESSION_INBOX_EDIT,
        serde_json::to_value(InboxEditParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: second.item.id.clone(),
            content: "不应成功".to_owned(),
            attachments: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        edit_cancelled.error.expect("非 pending 编辑应拒绝").code,
        JsonRpcErrorCode::CONFLICT
    );
    let unauthorized = call_rpc(
        &service,
        &mut state,
        10,
        methods::SESSION_INBOX_ENQUEUE,
        serde_json::to_value(enqueue_params(
            &session_id,
            epoch + 1,
            "越权",
            DtoDelivery::Queue,
            None,
        ))
        .expect("参数"),
    )
    .await;
    assert_eq!(
        unauthorized.error.expect("过期 epoch").code,
        JsonRpcErrorCode::UNAUTHORIZED
    );
    repositories
        .configs
        .set_value(ConfigWrite {
            config_key: KEY_INBOX_MAX_PENDING_ITEMS.to_owned(),
            scope_type: ConfigScopeType::Session,
            scope_id: session_id.clone(),
            value: serde_json::json!(1),
            expected_version: None,
            actor: "test".to_owned(),
            reason: Some("limit".to_owned()),
        })
        .await
        .expect("设置上限");
    let limit = call_rpc(
        &service,
        &mut state,
        11,
        methods::SESSION_INBOX_ENQUEUE,
        serde_json::to_value(enqueue_params(
            &session_id,
            epoch,
            "超限",
            DtoDelivery::Queue,
            None,
        ))
        .expect("参数"),
    )
    .await;
    assert_eq!(
        limit.error.expect("超过 pending 上限").code,
        JsonRpcErrorCode::CONFLICT
    );
    let pending = list(&service, &mut state, 12, &session_id).await;
    assert_eq!(pending.items.len(), 1);
    assert_eq!(pending.items[0].content, "消息 A2");
    let steered = call_rpc(
        &service,
        &mut state,
        13,
        methods::SESSION_INBOX_STEER,
        serde_json::to_value(InboxSteerParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            item_id: first.item.id.clone(),
        })
        .expect("参数"),
    )
    .await;
    let steered: InboxSteerResult =
        serde_json::from_value(steered.result.expect("结果")).expect("解析");
    assert_eq!(steered.item.delivery, DtoDelivery::Steer);
}

#[tokio::test]
async fn dispatcher_drains_steer_before_queue_and_queue_one_by_one() {
    let root = temp_root("oc-inbox-drain");
    let (repositories, session_id) = setup_session(&root).await;
    let provider = Arc::new(RoutingProvider::new(vec![
        ("steer-1", final_response("S")),
        ("queue-1", final_response("Q1")),
        ("queue-2", final_response("Q2")),
    ]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "test",
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
    )
    .expect("CoreService");
    let mut state = initialized_state(&service).await;
    // 直接构造仓库入队不会触发 dispatcher 唤醒。
    for (content, delivery) in [
        ("queue-1", InboxDelivery::Queue),
        ("queue-2", InboxDelivery::Queue),
        ("steer-1", InboxDelivery::Steer),
    ] {
        repositories
            .inbox
            .enqueue(oc_core::domain::repositories::InboxEnqueue {
                session_id: session_id.clone(),
                content: content.to_owned(),
                attachments: Vec::new(),
                delivery,
                priority: InboxPriority::Normal,
                client_request_id: None,
                place_front: false,
                max_pending: None,
                now_ms: 1,
            })
            .await
            .expect("入队");
    }
    assert!(provider.requests().is_empty());
    let claim_result = call_rpc(
        &service,
        &mut state,
        1,
        methods::SESSION_CONTROLLER_CLAIM,
        serde_json::json!({"session_id": session_id, "client_id": "client-a"}),
    )
    .await;
    assert!(claim_result.error.is_none());
    wait_until(3_000, || async {
        let pending_zero = repositories
            .inbox
            .count_pending(&session_id)
            .await
            .map(|count| count == 0)
            .unwrap_or(false);
        pending_zero && provider.requests().len() == 3
    })
    .await;
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("消息");
    let users: Vec<&str> = messages
        .iter()
        .filter(|message| message.role == oc_protocol::MessageRole::User)
        .map(|message| message.content.as_str())
        .collect();
    assert_eq!(users, vec!["steer-1", "queue-1", "queue-2"]);
    assert_eq!(provider.requests().len(), 3);
}
