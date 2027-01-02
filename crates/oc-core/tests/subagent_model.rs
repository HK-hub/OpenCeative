//! 子代理模型继承与锁定测试：优先级、父策略传递、显式模型禁止 fallback、事件字段。

mod common;

use std::sync::Arc;

use common::harness_support::{final_response, tool_response};
use common::subagent_support::harness_for;
use common::{setup_session, temp_root};
use oc_core::harness::{
    DefaultRecoveryPolicy, FailureKind, HarnessSettings, MockProvider, ModelExecutionPolicy,
    ModelSelectionSource, ParentAwareSubagentModelResolver, PassthroughScopeResolver,
    ProviderError, RecoveryAction, RecoveryInput, RecoveryPolicy, RecoverySettings, RecoveryState,
    StateMachineAgentLoop, SubagentError, SubagentIsolation, SubagentModelResolver,
    SubagentProfile, SubagentRequest,
};
use oc_protocol::{EventKind, Session, tools};
use serde_json::json;
use tokio::sync::watch;

fn session_stub() -> Session {
    Session {
        id: "parent".to_owned(),
        project_id: "project".to_owned(),
        mode: "code".to_owned(),
        agent_profile: None,
        title: "parent".to_owned(),
        cwd: ".".to_owned(),
        additional_dirs: Vec::new(),
        worktree: None,
        parent_session_id: None,
        delegation_depth: 0,
        controller: None,
        forked_from_session_id: None,
        forked_from_message_id: None,
        forked_at_ms: None,
        created_at_ms: 0,
        updated_at_ms: 0,
    }
}

fn profile(model: Option<&str>) -> SubagentProfile {
    SubagentProfile {
        name: "general-purpose".to_owned(),
        description: "test".to_owned(),
        prompt_template: "test".to_owned(),
        allowed_tools: None,
        model: model.map(str::to_owned),
        max_model_calls: None,
    }
}

fn request(model: Option<&str>, parent_policy: Option<ModelExecutionPolicy>) -> SubagentRequest {
    SubagentRequest {
        parent_session_id: "parent".to_owned(),
        description: "delegation".to_owned(),
        prompt: "prompt".to_owned(),
        subagent_type: "general-purpose".to_owned(),
        run_in_background: false,
        fork_context: false,
        isolation: SubagentIsolation::None,
        model: model.map(str::to_owned),
        parent_policy,
    }
}

fn resolver() -> ParentAwareSubagentModelResolver {
    ParentAwareSubagentModelResolver::new(
        Arc::new(PassthroughScopeResolver),
        Arc::new(HarnessSettings {
            default_model: "scope-model".to_owned(),
            ..HarnessSettings::default()
        }),
    )
}

#[tokio::test]
async fn resolver_prefers_request_then_profile_then_parent_policy_then_scope() {
    let parent = session_stub();
    let resolver = resolver();
    let request_policy = resolver
        .resolve(
            &request(Some("request-model"), None),
            &profile(Some("profile-model")),
            &parent,
        )
        .await
        .expect("请求模型");
    assert_eq!(request_policy.model, "request-model");
    assert_eq!(request_policy.source, ModelSelectionSource::Request);
    assert!(!request_policy.allow_model_fallback);
    assert!(!request_policy.allow_skill_model_override);

    let profile_policy = resolver
        .resolve(
            &request(None, None),
            &profile(Some("profile-model")),
            &parent,
        )
        .await
        .expect("画像模型");
    assert_eq!(profile_policy.model, "profile-model");
    assert_eq!(profile_policy.source, ModelSelectionSource::Profile);
    assert!(!profile_policy.allow_model_fallback);

    let parent_policy = ModelExecutionPolicy::inherited(
        "parent-current",
        Some("parent-root".to_owned()),
        false,
        false,
    )
    .expect("父策略");
    let inherited = resolver
        .resolve(&request(None, Some(parent_policy)), &profile(None), &parent)
        .await
        .expect("继承父策略");
    assert_eq!(inherited.model, "parent-current");
    assert_eq!(inherited.source, ModelSelectionSource::InheritedParent);
    assert_eq!(inherited.parent_model.as_deref(), Some("parent-current"));
    assert!(!inherited.allow_model_fallback);
    assert!(!inherited.allow_skill_model_override);

    let scope = resolver
        .resolve(&request(None, None), &profile(None), &parent)
        .await
        .expect("作用域模型");
    assert_eq!(scope.model, "scope-model");
    assert_eq!(scope.source, ModelSelectionSource::InheritedParent);
    assert!(scope.allow_model_fallback);
    assert!(scope.allow_skill_model_override);
}

#[tokio::test]
async fn resolver_fails_closed_on_invalid_model() {
    let parent = session_stub();
    let error = resolver()
        .resolve(&request(Some("  "), None), &profile(None), &parent)
        .await
        .expect_err("空模型应拒绝");
    assert!(matches!(error, SubagentError::InvalidRequest(_)));
    let error = resolver()
        .resolve(&request(None, None), &profile(Some("bad\nmodel")), &parent)
        .await
        .expect_err("控制字符模型应拒绝");
    assert!(matches!(error, SubagentError::ModelResolution { .. }));
}

#[test]
fn explicit_policy_blocks_overload_model_fallback_but_allows_transient_retry() {
    let policy = DefaultRecoveryPolicy;
    let settings = RecoverySettings {
        fallback_models: vec!["fallback-model".to_owned()],
        overload_fallback_threshold: 1,
        ..RecoverySettings::default()
    };
    let state = RecoveryState::new("explicit-model");
    let locked = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 3,
        finish_reason: None,
        allow_model_fallback: false,
    });
    assert_eq!(locked.action, RecoveryAction::Fail);
    let unlocked = policy.decide(RecoveryInput {
        failure: FailureKind::Overloaded,
        state: &state,
        settings: &settings,
        provider_attempts: 3,
        finish_reason: None,
        allow_model_fallback: true,
    });
    assert_eq!(
        unlocked.action,
        RecoveryAction::SwitchModel {
            model: "fallback-model".to_owned()
        }
    );
    let stream_retry = policy.decide(RecoveryInput {
        failure: FailureKind::StreamAborted,
        state: &state,
        settings: &settings,
        provider_attempts: 1,
        finish_reason: None,
        allow_model_fallback: false,
    });
    assert!(matches!(
        stream_retry.action,
        RecoveryAction::RetryStream { .. }
    ));
}

#[tokio::test]
async fn explicit_subagent_model_lock_prevents_fallback_and_emits_model_audit() {
    let root = temp_root("oc-subagent-model-lock");
    let (repositories, parent_session_id) = setup_session(&root).await;
    repositories
        .controllers
        .claim_controller(&parent_session_id, "client-a")
        .await
        .expect("认领 controller");
    let provider = Arc::new(MockProvider::new(Vec::new()));
    provider.push_response(tool_response(
        "call_sub",
        tools::SUBAGENT,
        r#"{"description":"廉价模型任务","prompt":"执行子任务","model":"cheap-model"}"#,
    ));
    provider.push_error(ProviderError::Overloaded {
        retry_after_ms: None,
        attempts: 3,
    });
    provider.push_response(final_response("父代理已处理失败"));
    let settings = HarnessSettings {
        recovery: RecoverySettings {
            fallback_models: vec!["fallback-model".to_owned()],
            overload_fallback_threshold: 1,
            ..RecoverySettings::default()
        },
        ..HarnessSettings::default()
    };
    let harness = harness_for(
        Arc::clone(&provider) as Arc<dyn oc_core::harness::ChatProvider>,
        settings,
        &repositories,
    )
    .await;
    let driver = StateMachineAgentLoop::from_harness(&harness);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let result = driver
        .run_turn(&parent_session_id, "委派任务".to_owned(), cancel_rx)
        .await
        .expect("父 turn 应完成");
    assert_eq!(result.final_response, "父代理已处理失败");
    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 3, "父 → 子失败 → 父，无 fallback 请求");
    assert_eq!(requests[1].model, "cheap-model");
    assert!(
        requests
            .iter()
            .all(|request| request.model != "fallback-model"),
        "显式模型失败不得自动切换 fallback"
    );
    let events = repositories
        .events
        .list_events(&parent_session_id, 0, 200)
        .await
        .expect("事件")
        .events;
    let started = events
        .iter()
        .find(|event| event.kind == EventKind::SubagentStarted)
        .expect("SubagentStarted");
    assert_eq!(
        started.payload,
        json!({
            "subagent_session_id": started.payload["subagent_session_id"],
            "subagent_type": "general-purpose",
            "isolation": "none",
            "worktree": null,
            "worktree_path": null,
            "worktree_branch": null,
            "description": "廉价模型任务",
            "background": false,
            "model": "cheap-model",
            "model_source": "request",
            "parent_model": null,
        })
    );
    let messages = repositories
        .messages
        .list_messages(&parent_session_id)
        .await
        .expect("消息");
    let tool_result = messages
        .iter()
        .find(|message| message.role == oc_protocol::MessageRole::Tool)
        .expect("子代理工具结果");
    assert!(tool_result.content.contains("cheap-model"));
    assert!(tool_result.content.contains("request"));
    assert!(tool_result.content.contains("overloaded"));
    assert!(
        !tool_result.content.contains("Authorization") && !tool_result.content.contains("api_key"),
        "错误文本不得泄露敏感信息"
    );
}
