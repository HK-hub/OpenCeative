//! 审批记忆：会话级/永久规则写入与审批列表/权限解释 RPC。

mod common;

use std::sync::Arc;

use common::{initialized_state, setup_session, temp_root};
use oc_core::CoreService;
use oc_core::config_system::{
    ConfigResolver, ConfigService, DefaultConfigValidator, EffectiveScope, KEY_PERMISSION_RULES,
};
use oc_core::harness::policy::PolicyAction;
use oc_core::harness::policy::{
    ApprovalRuleWriteRequest, ConfigPermissionRuleWriter, PermissionRuleConfig,
    PermissionRuleWriter,
};
use oc_protocol::{
    ApprovalListParams, ApprovalListResult, ApprovalRisk, JsonRpcErrorCode,
    PermissionExplainResult, RequestId, RpcRequest, RpcResponse, methods,
};
use serde_json::{Value, json};

async fn call(
    service: &CoreService,
    state: &mut oc_core::ConnectionState,
    id: i64,
    method: &str,
    params: Value,
) -> RpcResponse {
    service
        .handle(
            state,
            RpcRequest::from_params(RequestId::Integer(id), method, &params).expect("构造请求"),
        )
        .await
}

async fn load_rules(service: &ConfigService, scope: &EffectiveScope) -> Vec<PermissionRuleConfig> {
    let resolved = service
        .resolve(KEY_PERMISSION_RULES, scope)
        .await
        .expect("解析权限规则");
    serde_json::from_value(resolved.value).expect("解析规则数组")
}

#[tokio::test]
async fn approval_rule_writer_persists_session_and_permanent_rules() {
    let root = temp_root("oc-p2-approval-rule");
    let (repositories, session_id) = setup_session(&root).await;
    let service = Arc::new(ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    ));
    let writer =
        ConfigPermissionRuleWriter::new(repositories.configs.clone(), Arc::clone(&service));
    let scope = EffectiveScope {
        project_id: Some("project".to_owned()),
        session_id: Some(session_id.clone()),
        ..EffectiveScope::default()
    };
    writer
        .append_approval_rule(ApprovalRuleWriteRequest {
            session_id: session_id.clone(),
            effective_scope: scope.clone(),
            tool_name: "write_file".to_owned(),
            permanent: false,
        })
        .await
        .expect("写入会话级规则");
    let session_rules = load_rules(&service, &scope).await;
    assert!(session_rules.iter().any(|rule| {
        rule.effect == PolicyAction::Allow
            && rule.scope.session_id.as_deref() == Some(session_id.as_str())
            && matches!(
                &rule.subject,
                oc_core::harness::policy::PermissionSubjectConfig::Tool { tool }
                    if tool == "write_file"
            )
    }));

    writer
        .append_approval_rule(ApprovalRuleWriteRequest {
            session_id: session_id.clone(),
            effective_scope: scope.clone(),
            tool_name: "run_command".to_owned(),
            permanent: true,
        })
        .await
        .expect("写入永久规则");
    let user_rules = load_rules(&service, &EffectiveScope::default()).await;
    assert!(
        user_rules
            .iter()
            .any(|rule| rule.id == "approval:always:run_command")
    );
}

#[tokio::test]
async fn approval_list_and_permission_explain_rpc_return_structured_results() {
    let root = temp_root("oc-p2-approval-rpc");
    let (repositories, session_id) = setup_session(&root).await;
    let service =
        CoreService::new(repositories, common::TEST_AUTH_TOKEN, "test").expect("CoreService");
    let mut state = initialized_state(&service).await;
    let listed = call(
        &service,
        &mut state,
        10,
        methods::APPROVAL_LIST,
        json!({"session_id": session_id}),
    )
    .await;
    assert!(listed.error.is_none(), "{listed:?}");
    let result: ApprovalListResult =
        serde_json::from_value(listed.result.expect("result")).expect("解析审批列表");
    assert!(result.approvals.is_empty());

    let explained = call(
        &service,
        &mut state,
        11,
        methods::PERMISSION_EXPLAIN,
        json!({
            "session_id": session_id,
            "tool_name": "write_file",
            "arguments": {"path": "a.txt", "content": "x"}
        }),
    )
    .await;
    assert!(explained.error.is_none(), "{explained:?}");
    let result: PermissionExplainResult =
        serde_json::from_value(explained.result.expect("result")).expect("解析权限解释");
    assert!(["allow", "ask", "deny"].contains(&result.action.as_str()));
    assert!(matches!(
        result.risk,
        ApprovalRisk::Low | ApprovalRisk::Medium | ApprovalRisk::High
    ));
    assert!(!result.reason.is_empty());
}

#[test]
fn approval_list_params_reexport_is_available() {
    let params = ApprovalListParams {
        session_id: "s".to_owned(),
    };
    assert_eq!(params.session_id, "s");
    let _ = JsonRpcErrorCode::NOT_FOUND;
}
