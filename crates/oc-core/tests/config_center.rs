//! 配置中心契约测试：种子定义、作用域优先级、重启持久化、CAS 与审计。

mod common;

use common::config_support::{
    SEED_AUTO_COMPACT, SEED_COMMAND_TIMEOUT, SEED_EXECUTION_ENVIRONMENT, SEED_OPENAI_KEY,
    TEST_ACTOR, service_for, write,
};
use common::{in_memory_repositories, temp_root};
use oc_core::{
    ConfigError, ConfigFilter, ConfigHistoryEntry, ConfigResolver, ConfigScopeType,
    ConfigValueType, ConfigWrite, EffectiveScope, SqliteDatabase, clamp_history_limit,
};
use serde_json::{Value, json};

#[tokio::test]
async fn seeded_definitions_are_queryable_by_category_and_tag() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);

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
    let root = temp_root("opencreative-config-test");
    let database = root.join("config.db");

    {
        let database_handle = SqliteDatabase::open(&database).await.expect("打开文件库");
        let repositories = database_handle.repositories();
        let service = service_for(&repositories);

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

    let reopened = SqliteDatabase::open(&database)
        .await
        .expect("重启后重新打开");
    let repositories = reopened.repositories();
    let service = service_for(&repositories);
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
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);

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
