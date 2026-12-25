//! 配置写入校验测试：类型、约束、只读、作用域与凭据引用。

mod common;

use common::config_support::{
    SEED_AUTO_COMPACT, SEED_CONTEXT_WINDOW, SEED_EXECUTION_ENVIRONMENT, SEED_OPENAI_KEY,
    TEST_ACTOR, service_for, write,
};
use common::in_memory_repositories;
use oc_core::{ConfigError, ConfigScopeType, ConfigWrite, parse_user_config_value};
use serde_json::json;

#[tokio::test]
async fn invalid_writes_are_rejected_with_typed_errors() {
    let repositories = in_memory_repositories().await;
    let service = service_for(&repositories);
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
