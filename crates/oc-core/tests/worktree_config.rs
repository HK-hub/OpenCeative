//! Worktree 配置测试：超时种子、默认值、覆盖与范围校验。

mod common;

use std::sync::Arc;

use oc_core::config_system::{
    ConfigFilter, ConfigService, ConfigWrite, DefaultConfigValidator, EffectiveScope,
    KEY_WORKTREE_ENABLED, KEY_WORKTREE_GH_TIMEOUT_MS, KEY_WORKTREE_GIT_TIMEOUT_MS,
};
use oc_core::harness::HarnessSettings;
use oc_core::{ConfigScopeType, Repositories, RuntimeConfig};
use serde_json::json;

fn service(repositories: &Repositories) -> ConfigService {
    ConfigService::new(
        repositories.configs.clone(),
        Arc::new(DefaultConfigValidator),
    )
}

async fn set_value(
    config: &ConfigService,
    key: &str,
    value: serde_json::Value,
) -> Result<(), oc_core::config_system::ConfigError> {
    config
        .set(ConfigWrite {
            config_key: key.to_owned(),
            scope_type: ConfigScopeType::User,
            scope_id: String::new(),
            value,
            expected_version: None,
            actor: "test".to_owned(),
            reason: None,
        })
        .await
        .map(|_| ())
}

#[tokio::test]
async fn worktree_timeout_seeds_resolve_and_validate() {
    let repositories = common::in_memory_repositories().await;
    let config = service(&repositories);
    let definitions = config
        .list_definitions(ConfigFilter {
            category: Some("worktree".to_owned()),
            tag: None,
        })
        .await
        .expect("查询 worktree 配置");
    assert_eq!(definitions.len(), 3);
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("默认配置可解析");
    assert_eq!(
        runtime.settings.worktree,
        HarnessSettings::default().worktree
    );
    assert_eq!(runtime.settings.worktree.git_timeout_ms, 60_000);
    assert_eq!(runtime.settings.worktree.gh_timeout_ms, 60_000);
    assert!(
        definitions
            .iter()
            .any(|definition| definition.config_key == KEY_WORKTREE_ENABLED)
    );

    set_value(&config, KEY_WORKTREE_GIT_TIMEOUT_MS, json!(12_345))
        .await
        .expect("写入 Git 超时");
    set_value(&config, KEY_WORKTREE_GH_TIMEOUT_MS, json!(23_456))
        .await
        .expect("写入 gh 超时");
    let runtime = RuntimeConfig::resolve(&config, &EffectiveScope::default())
        .await
        .expect("覆盖配置可解析");
    assert_eq!(runtime.settings.worktree.git_timeout_ms, 12_345);
    assert_eq!(runtime.settings.worktree.gh_timeout_ms, 23_456);
    assert!(
        set_value(&config, KEY_WORKTREE_GIT_TIMEOUT_MS, json!(999))
            .await
            .is_err()
    );
}
