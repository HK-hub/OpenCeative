//! Agent 体系白盒测试：注册表、定义校验与工具白名单视图。

use std::sync::Arc;

use oc_agent::LoopStrategy;

use crate::harness::agent::{
    AgentDefinition, AgentKind, AgentRegistry, ScopedToolRegistry, validate_definition,
};
use crate::harness::tools::{InMemoryToolRegistry, ToolRegistry};

#[test]
fn builtin_registry_exposes_default_react_agent() {
    let registry = AgentRegistry::builtin();
    let definitions = registry.definitions();
    assert_eq!(definitions.len(), 1);
    assert_eq!(definitions[0].kind, AgentKind::ReAct);
    assert_eq!(definitions[0].strategy, LoopStrategy::ReAct);
    assert!(definitions[0].allowed_tools.is_none());
    assert!(definitions[0].system_prompt.is_none());
}

#[test]
fn validate_definition_rejects_empty_id_and_lists_kind() {
    let mut definition = AgentDefinition::react_default();
    assert!(validate_definition(&definition).is_ok());
    definition.id = "   ".to_owned();
    assert!(validate_definition(&definition).is_err());
    assert_eq!(AgentKind::parse("react"), Some(AgentKind::ReAct));
    assert_eq!(AgentKind::parse("other"), None);
}

#[test]
fn scoped_registry_filters_definitions_specs_and_lookup() {
    let inner: Arc<dyn ToolRegistry> = Arc::new(InMemoryToolRegistry::builtin_code());
    let scoped = ScopedToolRegistry::new(inner, Some(vec!["read_file".to_owned()]));
    assert_eq!(scoped.names(), vec!["read_file".to_owned()]);
    assert_eq!(scoped.definitions().len(), 1);
    assert_eq!(scoped.specs().len(), 1);
    assert!(scoped.get("read_file").is_some());
    assert!(scoped.get("write_file").is_none(), "白名单外工具不可见");
}

#[test]
fn scoped_registry_without_allowlist_is_transparent() {
    let inner: Arc<dyn ToolRegistry> = Arc::new(InMemoryToolRegistry::builtin_code());
    let expected = inner.names();
    let scoped = ScopedToolRegistry::new(inner, None);
    assert_eq!(scoped.names(), expected);
}

#[tokio::test]
async fn harness_loop_factory_shares_runtime_ports() {
    let database = crate::SqliteDatabase::open_in_memory()
        .await
        .expect("打开内存库");
    let repositories = database.repositories();
    let provider: Arc<dyn crate::harness::ChatProvider> =
        Arc::new(crate::harness::MockProvider::new(vec![]));
    let harness = crate::harness::Harness::new(
        &repositories,
        Arc::clone(&provider),
        crate::harness::HarnessSettings::default(),
        Arc::new(crate::harness::AutoApprovalGateway::new(
            oc_protocol::ApprovalDecision::Allow,
        )),
    )
    .expect("装配 Harness");
    assert!(
        Arc::ptr_eq(&harness.tools, harness.loop_factory.tools()),
        "统一工厂必须与组合根共享同一工具注册表"
    );
    assert!(
        Arc::ptr_eq(&provider, harness.loop_factory.provider()),
        "统一工厂必须与组合根共享同一 Provider"
    );
    let _ = crate::harness::StateMachineAgentLoop::from_harness(&harness);
}
