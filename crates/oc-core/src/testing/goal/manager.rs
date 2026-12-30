//! Goal 管理器白盒测试：创建/替换、blocked 门槛、记账暂停与恢复窗口。

use oc_protocol::GoalStatus;

use crate::harness::goal::{
    DEFAULT_GOAL_MAX_TURNS, GoalAgentUpdateRequest, GoalError, GoalSetRequest, GoalSettings,
    GoalTurnOutcome,
};

use super::support::{SESSION, build_manager, set_request, turn};

#[tokio::test]
async fn manager_creates_replaces_and_validates_goal() {
    let (manager, repository) = build_manager();
    let settings = GoalSettings::default();
    let created = manager
        .set_user_goal(set_request("  完成任务  ", settings))
        .await
        .expect("创建目标");
    assert_eq!(created.objective, "完成任务");
    assert_eq!(created.max_turns, DEFAULT_GOAL_MAX_TURNS);
    assert_eq!(created.revision, 1);
    assert!(matches!(
        manager
            .create_agent_goal(set_request("另一个目标", settings))
            .await,
        Err(GoalError::AlreadyActive(_))
    ));
    let done = manager
        .update_from_agent(GoalAgentUpdateRequest {
            session_id: SESSION.to_owned(),
            status: GoalStatus::Complete,
            reason: None,
            settings,
        })
        .await
        .expect("标记完成");
    assert_eq!(done.status, GoalStatus::Complete);
    assert_eq!(done.revision, 2);
    let replaced = manager
        .create_agent_goal(GoalSetRequest {
            max_turns: Some(5),
            token_budget: Some(1_000),
            ..set_request("新目标", settings)
        })
        .await
        .expect("替换已完成目标");
    assert_ne!(replaced.goal_id, created.goal_id);
    assert_eq!(replaced.max_turns, 5);
    assert!(matches!(
        manager.set_user_goal(set_request("   ", settings)).await,
        Err(GoalError::InvalidObjective(_))
    ));
    assert!(matches!(
        manager
            .set_user_goal(GoalSetRequest {
                max_turns: Some(0),
                ..set_request("目标", settings)
            })
            .await,
        Err(GoalError::InvalidArguments(_))
    ));
    let events = repository
        .events
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    assert_eq!(events, vec!["created", "updated", "replaced"]);
    let goal = manager.get(SESSION).await.expect("读取").expect("目标");
    assert_eq!(goal, replaced);
}

#[tokio::test]
async fn manager_blocked_requires_turn_threshold_and_reason() {
    let (manager, _repository) = build_manager();
    let settings = GoalSettings::default();
    manager
        .set_user_goal(set_request("长任务", settings))
        .await
        .expect("创建目标");
    let early = manager
        .update_from_agent(GoalAgentUpdateRequest {
            session_id: SESSION.to_owned(),
            status: GoalStatus::Blocked,
            reason: Some("缺少凭据".to_owned()),
            settings,
        })
        .await;
    assert!(matches!(early, Err(GoalError::BlockedTooEarly { .. })));
    for _ in 0..settings.blocked_after_turns {
        manager
            .record_turn(turn(true, 10, GoalTurnOutcome::Completed, settings))
            .await
            .expect("记账");
    }
    assert!(matches!(
        manager
            .update_from_agent(GoalAgentUpdateRequest {
                session_id: SESSION.to_owned(),
                status: GoalStatus::Blocked,
                reason: Some("   ".to_owned()),
                settings,
            })
            .await,
        Err(GoalError::InvalidArguments(_))
    ));
    let blocked = manager
        .update_from_agent(GoalAgentUpdateRequest {
            session_id: SESSION.to_owned(),
            status: GoalStatus::Blocked,
            reason: Some("缺少凭据".to_owned()),
            settings,
        })
        .await
        .expect("阻塞");
    assert_eq!(blocked.status, GoalStatus::Blocked);
    assert_eq!(blocked.last_reason.as_deref(), Some("缺少凭据"));
    assert!(matches!(
        manager
            .update_from_agent(GoalAgentUpdateRequest {
                session_id: SESSION.to_owned(),
                status: GoalStatus::Complete,
                reason: None,
                settings,
            })
            .await,
        Err(GoalError::InvalidTransition { .. })
    ));
}

#[tokio::test]
async fn manager_record_turn_pauses_on_budget_turns_progress_cancel_and_failure() {
    let settings = GoalSettings::default();

    let (manager, _repo) = build_manager();
    manager
        .set_user_goal(GoalSetRequest {
            token_budget: Some(100),
            ..set_request("预算目标", settings)
        })
        .await
        .expect("创建");
    let first = manager
        .record_turn(turn(true, 60, GoalTurnOutcome::Completed, settings))
        .await
        .expect("第 1 轮");
    assert!(first.continue_goal);
    let limited = manager
        .record_turn(turn(true, 40, GoalTurnOutcome::Completed, settings))
        .await
        .expect("第 2 轮");
    let limited_goal = limited.goal.expect("目标");
    assert_eq!(limited_goal.status, GoalStatus::BudgetLimited);
    assert_eq!(limited_goal.tokens_used, 100);
    assert_eq!(
        limited_goal.last_reason.as_deref(),
        Some("budget_limited:token")
    );
    assert!(!limited.continue_goal);

    let (manager, _repo) = build_manager();
    manager
        .set_user_goal(GoalSetRequest {
            max_turns: Some(2),
            ..set_request("轮次目标", settings)
        })
        .await
        .expect("创建");
    manager
        .record_turn(turn(true, 1, GoalTurnOutcome::Completed, settings))
        .await
        .expect("第 1 轮");
    let capped = manager
        .record_turn(turn(true, 1, GoalTurnOutcome::Completed, settings))
        .await
        .expect("第 2 轮");
    let capped_goal = capped.goal.expect("目标");
    assert_eq!(capped_goal.status, GoalStatus::Paused);
    assert_eq!(capped_goal.last_reason.as_deref(), Some("paused:max_turns"));

    let (manager, _repo) = build_manager();
    let no_progress_settings = GoalSettings {
        no_progress_turns: 2,
        ..settings
    };
    manager
        .set_user_goal(set_request("无进展目标", no_progress_settings))
        .await
        .expect("创建");
    manager
        .record_turn(turn(
            false,
            1,
            GoalTurnOutcome::Completed,
            no_progress_settings,
        ))
        .await
        .expect("无进展 1");
    let stalled = manager
        .record_turn(turn(
            false,
            1,
            GoalTurnOutcome::Completed,
            no_progress_settings,
        ))
        .await
        .expect("无进展 2");
    assert_eq!(stalled.goal.expect("目标").status, GoalStatus::Paused);

    let (manager, _repo) = build_manager();
    manager
        .set_user_goal(set_request("取消目标", settings))
        .await
        .expect("创建");
    let cancelled = manager
        .record_turn(turn(true, 5, GoalTurnOutcome::Cancelled, settings))
        .await
        .expect("取消记账");
    assert_eq!(
        cancelled.goal.expect("目标").last_reason.as_deref(),
        Some("cancelled")
    );

    let (manager, _repo) = build_manager();
    manager
        .set_user_goal(set_request("失败目标", settings))
        .await
        .expect("创建");
    let failed = manager
        .record_turn(turn(true, 5, GoalTurnOutcome::Failed, settings))
        .await
        .expect("失败记账");
    assert_eq!(
        failed.goal.expect("目标").last_reason.as_deref(),
        Some("turn_failed")
    );
}

#[tokio::test]
async fn manager_resume_opens_new_window_and_clear_removes_goal() {
    let (manager, _repo) = build_manager();
    let settings = GoalSettings::default();
    manager
        .set_user_goal(GoalSetRequest {
            token_budget: Some(10),
            ..set_request("恢复目标", settings)
        })
        .await
        .expect("创建");
    let limited = manager
        .record_turn(turn(true, 10, GoalTurnOutcome::Completed, settings))
        .await
        .expect("记账");
    assert_eq!(
        limited.goal.expect("目标").status,
        GoalStatus::BudgetLimited
    );
    let resumed = manager
        .resume(SESSION)
        .await
        .expect("恢复")
        .expect("已恢复");
    assert_eq!(resumed.status, GoalStatus::Active);
    assert_eq!(resumed.turn_count, 0);
    assert_eq!(resumed.tokens_used, 0);
    assert_eq!(resumed.no_progress_turns, 0);
    assert_eq!(resumed.last_reason, None);
    let paused = manager
        .pause(SESSION, "user_paused")
        .await
        .expect("暂停")
        .expect("已暂停");
    assert_eq!(paused.status, GoalStatus::Paused);
    assert!(
        manager
            .pause(SESSION, "user_paused")
            .await
            .expect("幂等")
            .is_none()
    );
    assert!(manager.clear(SESSION).await.expect("清除"));
    assert!(!manager.clear(SESSION).await.expect("再次清除"));
    assert!(manager.get(SESSION).await.expect("读取").is_none());
}
