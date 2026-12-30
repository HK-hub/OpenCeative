//! 会话目标（Goal）RPC、controller 校验、事件与持久化集成测试。

mod common;

use std::sync::Arc;

use common::goal_support::{call_rpc, claim, decode_goal};
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use oc_core::harness::MockProvider;
use oc_core::{CoreService, SqliteDatabase};
use oc_protocol::{
    EventKind, GoalControlParams, GoalGetParams, GoalSetParams, GoalStatus, JsonRpcErrorCode,
    methods,
};

#[tokio::test]
async fn goal_rpc_crud_events_and_controller_checks() {
    let root = temp_root("oc-goal-rpc");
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

    let empty = decode_goal(
        call_rpc(
            &service,
            &mut state,
            1,
            methods::GOAL_GET,
            serde_json::to_value(GoalGetParams {
                session_id: session_id.clone(),
            })
            .expect("参数"),
        )
        .await,
    );
    assert!(empty.goal.is_none());
    assert!(!empty.changed);

    let denied = call_rpc(
        &service,
        &mut state,
        2,
        methods::GOAL_SET,
        serde_json::to_value(GoalSetParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch + 1,
            objective: "不应成功".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        denied.error.expect("应拒绝过期 epoch").code,
        JsonRpcErrorCode::UNAUTHORIZED
    );

    let first = decode_goal(
        call_rpc(
            &service,
            &mut state,
            3,
            methods::GOAL_SET,
            serde_json::to_value(GoalSetParams {
                session_id: session_id.clone(),
                client_id: "client-a".to_owned(),
                lease_epoch: epoch,
                objective: "  完成 Goal 子系统  ".to_owned(),
                max_turns: Some(20),
                token_budget: Some(5_000),
                request_budget: None,
                active_time_budget_ms: None,
            })
            .expect("参数"),
        )
        .await,
    );
    let first_goal = first.goal.expect("目标");
    assert!(first.changed);
    assert_eq!(first_goal.objective, "完成 Goal 子系统");
    assert_eq!(first_goal.status, GoalStatus::Active);
    assert_eq!(first_goal.max_turns, 20);
    assert_eq!(first_goal.token_budget, Some(5_000));
    assert_eq!(first_goal.revision, 1);

    let replaced = decode_goal(
        call_rpc(
            &service,
            &mut state,
            4,
            methods::GOAL_SET,
            serde_json::to_value(GoalSetParams {
                session_id: session_id.clone(),
                client_id: "client-a".to_owned(),
                lease_epoch: epoch,
                objective: "替换后的目标".to_owned(),
                max_turns: None,
                token_budget: None,
                request_budget: None,
                active_time_budget_ms: None,
            })
            .expect("参数"),
        )
        .await,
    );
    let replaced_goal = replaced.goal.expect("替换目标");
    assert_ne!(replaced_goal.goal_id, first_goal.goal_id);
    assert_eq!(replaced_goal.max_turns, 50);

    let control = || GoalControlParams {
        session_id: session_id.clone(),
        client_id: "client-a".to_owned(),
        lease_epoch: epoch,
    };
    let paused = decode_goal(
        call_rpc(
            &service,
            &mut state,
            5,
            methods::GOAL_PAUSE,
            serde_json::to_value(control()).expect("参数"),
        )
        .await,
    );
    assert!(paused.changed);
    let paused_goal = paused.goal.expect("暂停目标");
    assert_eq!(paused_goal.status, GoalStatus::Paused);
    assert_eq!(paused_goal.last_reason.as_deref(), Some("user_paused"));
    assert_eq!(paused_goal.revision, 2);

    let pause_again = decode_goal(
        call_rpc(
            &service,
            &mut state,
            6,
            methods::GOAL_PAUSE,
            serde_json::to_value(control()).expect("参数"),
        )
        .await,
    );
    assert!(!pause_again.changed);
    assert_eq!(pause_again.goal.expect("原目标").status, GoalStatus::Paused);

    let resumed = decode_goal(
        call_rpc(
            &service,
            &mut state,
            7,
            methods::GOAL_RESUME,
            serde_json::to_value(control()).expect("参数"),
        )
        .await,
    );
    assert!(resumed.changed);
    let resumed_goal = resumed.goal.expect("恢复目标");
    assert_eq!(resumed_goal.status, GoalStatus::Active);
    assert_eq!(resumed_goal.revision, 3);

    let invalid = call_rpc(
        &service,
        &mut state,
        8,
        methods::GOAL_SET,
        serde_json::to_value(GoalSetParams {
            session_id: session_id.clone(),
            client_id: "client-a".to_owned(),
            lease_epoch: epoch,
            objective: "   ".to_owned(),
            max_turns: None,
            token_budget: None,
            request_budget: None,
            active_time_budget_ms: None,
        })
        .expect("参数"),
    )
    .await;
    assert_eq!(
        invalid.error.expect("空目标应失败").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    let updated = events
        .iter()
        .filter(|event| event.kind == EventKind::GoalUpdated)
        .count();
    assert_eq!(updated, 4, "created/replaced/pause/resume 各一条");
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::GoalUpdated
                && event.payload["action"] == "created")
    );
    assert!(
        events
            .iter()
            .any(|event| event.kind == EventKind::GoalUpdated
                && event.payload["action"] == "replaced")
    );

    let cleared = decode_goal(
        call_rpc(
            &service,
            &mut state,
            9,
            methods::GOAL_CLEAR,
            serde_json::to_value(control()).expect("参数"),
        )
        .await,
    );
    assert!(cleared.changed);
    assert!(cleared.goal.is_none());
    let cleared_again = decode_goal(
        call_rpc(
            &service,
            &mut state,
            10,
            methods::GOAL_CLEAR,
            serde_json::to_value(control()).expect("参数"),
        )
        .await,
    );
    assert!(!cleared_again.changed);
    let events = repositories
        .events
        .list_events(&session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == EventKind::GoalCleared)
            .count(),
        1
    );
    let summary = service
        .session_summary(&session_id)
        .await
        .expect("摘要投影")
        .expect("摘要");
    assert!(summary.last_event_seq >= 6);
}

#[tokio::test]
async fn goal_persists_across_database_reopen() {
    let root = temp_root("oc-goal-persist");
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
    let created = decode_goal(
        call_rpc(
            &service,
            &mut state,
            1,
            methods::GOAL_SET,
            serde_json::to_value(GoalSetParams {
                session_id: session_id.clone(),
                client_id: "client-a".to_owned(),
                lease_epoch: epoch,
                objective: "跨重启保留目标".to_owned(),
                max_turns: Some(9),
                token_budget: Some(900),
                request_budget: None,
                active_time_budget_ms: None,
            })
            .expect("参数"),
        )
        .await,
    )
    .goal
    .expect("创建目标");
    drop(service);
    let reopened = SqliteDatabase::open(root.join("core.db"))
        .await
        .expect("重新打开数据库");
    let reloaded = reopened
        .repositories()
        .goals
        .get(&session_id)
        .await
        .expect("读取目标")
        .expect("目标存在");
    assert_eq!(reloaded, created);
}
