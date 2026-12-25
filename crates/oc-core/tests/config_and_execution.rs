//! 验证数据库配置中心与执行环境解析的端到端契约。
//!
//! 覆盖：种子定义、分类/标签过滤、作用域优先级、版本 CAS、审计历史、
//! 非法写入拒绝、重启持久化，以及 `execution.environment` 的 fail-closed 解析。

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use oc_core::harness::{
    CancelToken, ExecutionCapabilities, ExecutionEnvironment, ExecutionEnvironmentError,
    ExecutionEnvironmentKind, ExecutionEnvironmentRegistry, ExecutionEnvironmentResolver,
    ExecutionFuture, ExecutionHandle, ExecutionRequest, PreparedExecution,
};
use oc_core::{
    ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigResolver, ConfigScopeType, ConfigService,
    ConfigValueType, ConfigWrite, ConnectionState, CoreService, DefaultConfigValidator,
    EffectiveScope, KEY_EXECUTION_ENVIRONMENT, ResolvedConfig, Store, clamp_history_limit,
    parse_user_config_value,
};
use oc_protocol::{
    ClientInfo, ConfigGetParams, ConfigHistoryParams, ConfigHistoryResult, ConfigListParams,
    ConfigListResult, ConfigResolvedDto, ConfigSetParams, ConfigUnsetParams, ConfigUnsetResult,
    ConfigValueDto, InitializeParams, JsonRpcErrorCode, PROTOCOL_VERSION, RequestId, RpcRequest,
    capabilities, methods,
};
use serde_json::{Value, json};

const SEED_EXECUTION_ENVIRONMENT: &str = KEY_EXECUTION_ENVIRONMENT;
const SEED_OPENAI_KEY: &str = "provider.openai.api_key";
const SEED_AUTO_COMPACT: &str = "harness.auto_compact";
const SEED_CONTEXT_WINDOW: &str = "harness.context_window_tokens";
const SEED_COMMAND_TIMEOUT: &str = "tools.command_timeout_ms";
const TEST_ACTOR: &str = "test-cli";

fn temp_root() -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("opencreative-config-test-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&root).expect("临时目录必须可创建");
    root
}

fn service_for(store: &Store) -> ConfigService {
    ConfigService::new(Arc::new(store.clone()), Arc::new(DefaultConfigValidator))
}

fn write(key: &str, scope_type: ConfigScopeType, scope_id: &str, value: Value) -> ConfigWrite {
    ConfigWrite {
        config_key: key.to_owned(),
        scope_type,
        scope_id: scope_id.to_owned(),
        value,
        expected_version: None,
        actor: TEST_ACTOR.to_owned(),
        reason: None,
    }
}

#[tokio::test]
async fn seeded_definitions_are_queryable_by_category_and_tag() {
    let store = Store::open_in_memory().await.expect("内存库可打开");
    let service = service_for(&store);

    let all = service
        .list_definitions(ConfigFilter::default())
        .await
        .expect("列出全部定义");
    assert!(
        all.iter()
            .any(|definition| definition.config_key == SEED_EXECUTION_ENVIRONMENT),
        "必须包含 execution.environment 种子定义"
    );

    let environment = service
        .get_definition(SEED_EXECUTION_ENVIRONMENT)
        .await
        .expect("读取 execution.environment 定义");
    assert_eq!(environment.category, "execution");
    assert_eq!(environment.value_type, ConfigValueType::Enum);
    assert_eq!(environment.default_value, json!("native"));
    assert!(!environment.description.is_empty());
    assert!(environment.tags.iter().any(|tag| tag == "sandbox"));
    assert!(
        environment
            .constraints
            .get("allowed_values")
            .and_then(Value::as_array)
            .is_some_and(|allowed| allowed.contains(&json!("native"))
                && allowed.contains(&json!("sandboxed")))
    );

    let execution = service
        .list_definitions(ConfigFilter {
            category: Some("execution".to_owned()),
            tag: None,
        })
        .await
        .expect("按分类过滤");
    assert!(!execution.is_empty());
    assert!(
        execution
            .iter()
            .all(|definition| definition.category == "execution")
    );

    let credential = service
        .list_definitions(ConfigFilter {
            category: None,
            tag: Some("credential".to_owned()),
        })
        .await
        .expect("按标签过滤");
    assert!(
        credential
            .iter()
            .any(|definition| definition.config_key == SEED_OPENAI_KEY)
    );
    assert!(credential.iter().all(|definition| definition.is_secret_ref));

    let missing = service
        .get_definition("does.not.exist")
        .await
        .expect_err("未知键必须报错");
    assert!(matches!(missing, ConfigError::DefinitionNotFound(_)));
}

#[tokio::test]
async fn scope_priority_and_restart_persistence_hold() {
    let root = temp_root();
    let database = root.join("config.db");

    {
        let store = Store::open(&database).await.expect("打开文件库");
        let service = service_for(&store);

        let base = service
            .resolve(SEED_COMMAND_TIMEOUT, &EffectiveScope::default())
            .await
            .expect("默认值可解析");
        assert_eq!(base.value, json!(120_000));
        assert!(base.source_scope_type.is_none());

        service
            .set(write(
                SEED_COMMAND_TIMEOUT,
                ConfigScopeType::User,
                "",
                json!(30_000),
            ))
            .await
            .expect("写入 user 作用域");
        service
            .set(write(
                SEED_COMMAND_TIMEOUT,
                ConfigScopeType::Project,
                "p1",
                json!(40_000),
            ))
            .await
            .expect("写入 project 作用域");
        service
            .set(write(
                SEED_COMMAND_TIMEOUT,
                ConfigScopeType::Mode,
                "code",
                json!(50_000),
            ))
            .await
            .expect("写入 mode 作用域");
        service
            .set(write(
                SEED_COMMAND_TIMEOUT,
                ConfigScopeType::AgentProfile,
                "reviewer",
                json!(60_000),
            ))
            .await
            .expect("写入 agent_profile 作用域");
        service
            .set(write(
                SEED_COMMAND_TIMEOUT,
                ConfigScopeType::Session,
                "s1",
                json!(70_000),
            ))
            .await
            .expect("写入 session 作用域");

        let user_only = service
            .resolve(SEED_COMMAND_TIMEOUT, &EffectiveScope::default())
            .await
            .expect("仅 user 命中");
        assert_eq!(user_only.value, json!(30_000));
        assert_eq!(user_only.source_scope_type, Some(ConfigScopeType::User));

        let other_project = service
            .resolve(
                SEED_COMMAND_TIMEOUT,
                &EffectiveScope {
                    project_id: Some("p2".to_owned()),
                    ..EffectiveScope::default()
                },
            )
            .await
            .expect("其他项目不命中 project 覆盖");
        assert_eq!(other_project.value, json!(30_000));

        let project = service
            .resolve(
                SEED_COMMAND_TIMEOUT,
                &EffectiveScope {
                    project_id: Some("p1".to_owned()),
                    ..EffectiveScope::default()
                },
            )
            .await
            .expect("project 覆盖 user");
        assert_eq!(project.value, json!(40_000));
        assert_eq!(project.source_scope_type, Some(ConfigScopeType::Project));
        assert_eq!(project.source_scope_id.as_deref(), Some("p1"));
        assert_eq!(project.source_version, Some(1));

        let mode = service
            .resolve(
                SEED_COMMAND_TIMEOUT,
                &EffectiveScope {
                    project_id: Some("p1".to_owned()),
                    mode: Some("code".to_owned()),
                    ..EffectiveScope::default()
                },
            )
            .await
            .expect("mode 覆盖 project");
        assert_eq!(mode.value, json!(50_000));

        let profile = service
            .resolve(
                SEED_COMMAND_TIMEOUT,
                &EffectiveScope {
                    project_id: Some("p1".to_owned()),
                    mode: Some("code".to_owned()),
                    agent_profile: Some("reviewer".to_owned()),
                    ..EffectiveScope::default()
                },
            )
            .await
            .expect("agent_profile 覆盖 mode");
        assert_eq!(profile.value, json!(60_000));

        let full_scope = EffectiveScope {
            project_id: Some("p1".to_owned()),
            mode: Some("code".to_owned()),
            agent_profile: Some("reviewer".to_owned()),
            session_id: Some("s1".to_owned()),
        };
        let session = service
            .resolve(SEED_COMMAND_TIMEOUT, &full_scope)
            .await
            .expect("session 覆盖 agent_profile");
        assert_eq!(session.value, json!(70_000));
        assert_eq!(session.source_scope_type, Some(ConfigScopeType::Session));
        assert_eq!(session.source_scope_id.as_deref(), Some("s1"));

        let boolean_default = service
            .resolve(SEED_AUTO_COMPACT, &EffectiveScope::default())
            .await
            .expect("布尔默认值可解析");
        assert_eq!(boolean_default.value, json!(true));
        assert_eq!(
            boolean_default.definition.value_type,
            ConfigValueType::Boolean
        );
    }

    let reopened = Store::open(&database).await.expect("重启后重新打开");
    let service = service_for(&reopened);
    let persisted = service
        .resolve(
            SEED_COMMAND_TIMEOUT,
            &EffectiveScope {
                project_id: Some("p1".to_owned()),
                mode: Some("code".to_owned()),
                agent_profile: Some("reviewer".to_owned()),
                session_id: Some("s1".to_owned()),
            },
        )
        .await
        .expect("重启后解析");
    assert_eq!(persisted.value, json!(70_000));
    assert_eq!(persisted.source_scope_type, Some(ConfigScopeType::Session));

    let listed = service
        .list_definitions(ConfigFilter::default())
        .await
        .expect("重启后列出定义");
    assert!(
        listed
            .iter()
            .any(|definition| definition.config_key == SEED_EXECUTION_ENVIRONMENT)
    );
}

#[tokio::test]
async fn version_cas_history_and_unset_are_audited() {
    let store = Store::open_in_memory().await.expect("内存库可打开");
    let service = service_for(&store);

    let first = service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::User,
            "",
            json!("sandboxed"),
        ))
        .await
        .expect("首次写入");
    assert_eq!(first.version, 1);

    let mut second_write = write(
        SEED_EXECUTION_ENVIRONMENT,
        ConfigScopeType::User,
        "",
        json!("native"),
    );
    second_write.expected_version = Some(1);
    second_write.reason = Some("切换回真实环境".to_owned());
    let second = service.set(second_write).await.expect("按版本 CAS 更新");
    assert_eq!(second.version, 2);

    let conflict = service
        .set(ConfigWrite {
            config_key: SEED_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!("sandboxed"),
            expected_version: Some(1),
            actor: TEST_ACTOR.to_owned(),
            reason: None,
        })
        .await
        .expect_err("过期版本必须冲突");
    assert_eq!(
        conflict,
        ConfigError::VersionConflict {
            expected: 1,
            actual: 2
        }
    );

    let third = service
        .set(ConfigWrite {
            config_key: SEED_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value: json!("sandboxed"),
            expected_version: Some(2),
            actor: "gui".to_owned(),
            reason: Some("GUI 切换沙箱".to_owned()),
        })
        .await
        .expect("最新版本可更新");
    assert_eq!(third.version, 3);

    let history: Vec<ConfigHistoryEntry> = service
        .history(SEED_EXECUTION_ENVIRONMENT, 0)
        .await
        .expect("读取历史");
    assert_eq!(history.len(), 3);
    assert_eq!(history[0].actor, "gui");
    assert_eq!(history[0].reason.as_deref(), Some("GUI 切换沙箱"));
    assert_eq!(history[0].old_value, Some(json!("native")));
    assert_eq!(history[0].new_value, Some(json!("sandboxed")));
    assert_eq!(history[2].old_value, None);
    assert_eq!(history[2].new_value, Some(json!("sandboxed")));
    assert_eq!(clamp_history_limit(0), 100);
    assert_eq!(clamp_history_limit(5_000), 1_000);

    let limited = service
        .history(SEED_EXECUTION_ENVIRONMENT, 2)
        .await
        .expect("限制历史条数");
    assert_eq!(limited.len(), 2);

    let removed = service
        .unset(SEED_EXECUTION_ENVIRONMENT, ConfigScopeType::User, "")
        .await
        .expect("删除覆盖值");
    assert!(removed);
    let removed_again = service
        .unset(SEED_EXECUTION_ENVIRONMENT, ConfigScopeType::User, "")
        .await
        .expect("重复删除不报错");
    assert!(!removed_again);

    let resolved = service
        .resolve(SEED_EXECUTION_ENVIRONMENT, &EffectiveScope::default())
        .await
        .expect("回落到默认值");
    assert_eq!(resolved.value, json!("native"));
    assert!(resolved.source_scope_type.is_none());

    let history_after_unset = service
        .history(SEED_EXECUTION_ENVIRONMENT, 10)
        .await
        .expect("删除后的历史");
    assert_eq!(history_after_unset.len(), 4);
    assert_eq!(history_after_unset[0].new_value, None);
    assert_eq!(history_after_unset[0].old_value, Some(json!("sandboxed")));
}

#[tokio::test]
async fn invalid_writes_are_rejected_with_typed_errors() {
    let store = Store::open_in_memory().await.expect("内存库可打开");
    let service = service_for(&store);
    let user = || (ConfigScopeType::User, "");

    let missing = service
        .set(ConfigWrite {
            config_key: "missing.key".to_owned(),
            scope_type: user().0,
            scope_id: user().1.to_owned(),
            value: json!("x"),
            expected_version: None,
            actor: TEST_ACTOR.to_owned(),
            reason: None,
        })
        .await
        .expect_err("未知配置键");
    assert!(matches!(missing, ConfigError::DefinitionNotFound(_)));

    let wrong_type = service
        .set(write(SEED_AUTO_COMPACT, user().0, user().1, json!("yes")))
        .await
        .expect_err("布尔类型校验");
    assert!(matches!(wrong_type, ConfigError::InvalidType(_)));

    let bad_enum = service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::User,
            "",
            json!("docker"),
        ))
        .await
        .expect_err("枚举值校验");
    assert!(matches!(bad_enum, ConfigError::InvalidValue(_)));

    let below_min = service
        .set(write(
            SEED_CONTEXT_WINDOW,
            ConfigScopeType::User,
            "",
            json!(1),
        ))
        .await
        .expect_err("最小值校验");
    assert!(matches!(below_min, ConfigError::InvalidValue(_)));

    let system_scope = service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::System,
            "",
            json!("native"),
        ))
        .await
        .expect_err("system 作用域只读");
    assert!(matches!(system_scope, ConfigError::ReadOnly(_)));

    let project_without_id = service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::Project,
            "",
            json!("native"),
        ))
        .await
        .expect_err("project 需要 scope_id");
    assert!(matches!(project_without_id, ConfigError::InvalidScope(_)));

    let user_with_id = service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::User,
            "p1",
            json!("native"),
        ))
        .await
        .expect_err("user 不允许 scope_id");
    assert!(matches!(user_with_id, ConfigError::InvalidScope(_)));

    let plaintext_secret = service
        .set(write(
            SEED_OPENAI_KEY,
            ConfigScopeType::User,
            "",
            json!("sk-plaintext-not-allowed"),
        ))
        .await
        .expect_err("凭据必须使用 credential_ref");
    assert!(matches!(plaintext_secret, ConfigError::InvalidType(_)));

    let credential_ref = service
        .set(write(
            SEED_OPENAI_KEY,
            ConfigScopeType::User,
            "",
            json!("credential:keyring/openai"),
        ))
        .await
        .expect("合法凭据引用可写入");
    assert_eq!(credential_ref.value, json!("credential:keyring/openai"));

    let unset_readonly = service
        .unset(SEED_EXECUTION_ENVIRONMENT, ConfigScopeType::System, "")
        .await
        .expect_err("system 不可删除");
    assert!(matches!(unset_readonly, ConfigError::ReadOnly(_)));

    assert_eq!(parse_user_config_value("true"), json!(true));
    assert_eq!(parse_user_config_value("120"), json!(120));
    assert_eq!(parse_user_config_value("sandboxed"), json!("sandboxed"));
    assert_eq!(parse_user_config_value("\"quoted\""), json!("quoted"));
}

/// 可用的假沙箱实现，仅用于验证解析器在注册可用后端后的路由结果。
struct AvailableSandbox;

impl ExecutionEnvironment for AvailableSandbox {
    fn kind(&self) -> ExecutionEnvironmentKind {
        ExecutionEnvironmentKind::Sandboxed
    }

    fn capabilities(&self) -> ExecutionCapabilities {
        ExecutionCapabilities {
            kind: ExecutionEnvironmentKind::Sandboxed,
            available: true,
            process_isolation: true,
            filesystem_isolation: true,
            network_isolation: true,
            pty_supported: false,
        }
    }

    fn check_available(&self) -> Result<(), ExecutionEnvironmentError> {
        Ok(())
    }

    fn prepare(
        &self,
        request: ExecutionRequest,
    ) -> Result<PreparedExecution, ExecutionEnvironmentError> {
        Ok(PreparedExecution { request })
    }

    fn spawn(
        &self,
        _prepared: PreparedExecution,
        _cancel: CancelToken,
    ) -> ExecutionFuture<'_, Result<ExecutionHandle, ExecutionEnvironmentError>> {
        Box::pin(async {
            Err(ExecutionEnvironmentError::Unavailable(
                "测试替身".to_owned(),
            ))
        })
    }
}

#[tokio::test]
async fn execution_environment_resolver_reads_database_config() {
    let store = Store::open_in_memory().await.expect("内存库可打开");
    let service = Arc::new(service_for(&store));

    let registry = Arc::new(ExecutionEnvironmentRegistry::builtin());
    let resolver = ExecutionEnvironmentResolver::new(
        Arc::clone(&registry),
        Arc::clone(&service) as Arc<dyn ConfigResolver>,
    );
    let default_environment = resolver
        .resolve(&EffectiveScope::default())
        .await
        .expect("默认解析真实环境");
    assert_eq!(default_environment.kind(), ExecutionEnvironmentKind::Native);

    service
        .set(write(
            SEED_EXECUTION_ENVIRONMENT,
            ConfigScopeType::User,
            "",
            json!("sandboxed"),
        ))
        .await
        .expect("写入 sandboxed");
    match resolver.resolve(&EffectiveScope::default()).await {
        Ok(environment) => panic!(
            "未实现的沙箱必须 fail closed，实际解析为 {:?}",
            environment.kind()
        ),
        Err(error) => assert!(matches!(error, ExecutionEnvironmentError::Unavailable(_))),
    }

    let mut registry_with_sandbox = ExecutionEnvironmentRegistry::builtin();
    registry_with_sandbox.insert(Arc::new(AvailableSandbox));
    let resolver_with_sandbox = ExecutionEnvironmentResolver::new(
        Arc::new(registry_with_sandbox),
        Arc::clone(&service) as Arc<dyn ConfigResolver>,
    );
    let sandboxed = resolver_with_sandbox
        .resolve(&EffectiveScope::default())
        .await
        .expect("注册可用沙箱后可解析");
    assert_eq!(sandboxed.kind(), ExecutionEnvironmentKind::Sandboxed);
    assert!(sandboxed.capabilities().available);

    store
        .config_set_value(ConfigWrite {
            config_key: SEED_EXECUTION_ENVIRONMENT.to_owned(),
            scope_type: ConfigScopeType::Project,
            scope_id: "p-corrupt".to_owned(),
            value: json!("unknown-runtime"),
            expected_version: None,
            actor: TEST_ACTOR.to_owned(),
            reason: Some("绕过校验器模拟损坏数据".to_owned()),
        })
        .await
        .expect("底层存储允许写入损坏值");
    match resolver_with_sandbox
        .resolve(&EffectiveScope {
            project_id: Some("p-corrupt".to_owned()),
            ..EffectiveScope::default()
        })
        .await
    {
        Ok(environment) => panic!(
            "损坏配置值必须显式报错，实际解析为 {:?}",
            environment.kind()
        ),
        Err(error) => assert!(matches!(
            error,
            ExecutionEnvironmentError::UnknownEnvironment(_)
        )),
    }
}

#[tokio::test]
async fn config_resolver_trait_object_returns_typed_snapshot() {
    let store = Store::open_in_memory().await.expect("内存库可打开");
    let service = service_for(&store);
    let resolver: Arc<dyn ConfigResolver> = Arc::new(service);
    let resolved: ResolvedConfig = resolver
        .resolve(SEED_EXECUTION_ENVIRONMENT, &EffectiveScope::default())
        .await
        .expect("通过 trait object 解析");
    assert_eq!(resolved.definition.config_key, SEED_EXECUTION_ENVIRONMENT);
    assert_eq!(resolved.value, json!("native"));
    assert_eq!(resolved.source_version, None);
}

async fn initialized_state(service: &CoreService) -> ConnectionState {
    let mut state = ConnectionState::default();
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::INITIALIZE,
                &InitializeParams {
                    protocol_version: PROTOCOL_VERSION.to_owned(),
                    client: ClientInfo {
                        name: "config-rpc-test".to_owned(),
                        version: "0.1.0".to_owned(),
                    },
                    capabilities: vec![capabilities::CONFIG_MANAGE.to_owned()],
                    auth_token: "secret-token".to_owned(),
                },
            )
            .expect("初始化请求"),
        )
        .await;
    assert!(response.error.is_none());
    state
}

#[tokio::test]
async fn config_rpc_roundtrip_exposes_definitions_values_and_history() {
    let store = Store::open_in_memory().await.expect("内存库");
    let service = CoreService::new(store, "secret-token", "0.1.0").expect("创建服务");
    let mut state = initialized_state(&service).await;

    let list = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(2),
                methods::CONFIG_LIST,
                &ConfigListParams {
                    category: Some("execution".to_owned()),
                    tag: None,
                },
            )
            .expect("list 请求"),
        )
        .await;
    let list: ConfigListResult =
        serde_json::from_value(list.result.expect("list 成功")).expect("解析 list");
    assert!(
        list.definitions
            .iter()
            .any(|definition| definition.config_key == KEY_EXECUTION_ENVIRONMENT)
    );

    let set = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(3),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("sandboxed"),
                    expected_version: None,
                    actor: "rpc-test".to_owned(),
                    reason: Some("RPC 切换".to_owned()),
                },
            )
            .expect("set 请求"),
        )
        .await;
    let stored: ConfigValueDto =
        serde_json::from_value(set.result.expect("set 成功")).expect("解析 set");
    assert_eq!(stored.version, 1);
    assert_eq!(stored.value, json!("sandboxed"));

    let get = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(4),
                methods::CONFIG_GET,
                &ConfigGetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    ..ConfigGetParams::default()
                },
            )
            .expect("get 请求"),
        )
        .await;
    let resolved: ConfigResolvedDto =
        serde_json::from_value(get.result.expect("get 成功")).expect("解析 get");
    assert_eq!(resolved.value, json!("sandboxed"));
    assert_eq!(resolved.source_scope_type.as_deref(), Some("user"));
    assert_eq!(resolved.source_version, Some(1));

    let conflict = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(5),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("native"),
                    expected_version: Some(9),
                    actor: "rpc-test".to_owned(),
                    reason: None,
                },
            )
            .expect("conflict 请求"),
        )
        .await;
    assert_eq!(
        conflict.error.expect("版本冲突").code,
        JsonRpcErrorCode::CONFLICT
    );

    let invalid = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(6),
                methods::CONFIG_SET,
                &ConfigSetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                    value: json!("docker"),
                    expected_version: None,
                    actor: "rpc-test".to_owned(),
                    reason: None,
                },
            )
            .expect("invalid 请求"),
        )
        .await;
    assert_eq!(
        invalid.error.expect("非法值").code,
        JsonRpcErrorCode::INVALID_PARAMS
    );

    let history = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(7),
                methods::CONFIG_HISTORY,
                &ConfigHistoryParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    limit: None,
                },
            )
            .expect("history 请求"),
        )
        .await;
    let history: ConfigHistoryResult =
        serde_json::from_value(history.result.expect("history 成功")).expect("解析 history");
    assert_eq!(history.entries.len(), 1);
    assert_eq!(history.entries[0].actor, "rpc-test");

    let unset = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(8),
                methods::CONFIG_UNSET,
                &ConfigUnsetParams {
                    config_key: KEY_EXECUTION_ENVIRONMENT.to_owned(),
                    scope_type: "user".to_owned(),
                    scope_id: String::new(),
                },
            )
            .expect("unset 请求"),
        )
        .await;
    let unset: ConfigUnsetResult =
        serde_json::from_value(unset.result.expect("unset 成功")).expect("解析 unset");
    assert!(unset.removed);
}
