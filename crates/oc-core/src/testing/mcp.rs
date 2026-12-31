//! MCP 白盒单元测试：能力解析与设置校验。

use serde_json::json;

use crate::harness::mcp::oauth_store::PersistentOAuthStore;
use crate::harness::mcp::{
    MAX_MCP_LIST_PAGES, MIN_MCP_RESOURCE_MAX_BYTES, McpServerCapabilities, McpSettings,
};

#[tokio::test]
async fn persistent_oauth_store_roundtrips_and_clears_credentials() {
    use rmcp::transport::auth::{CredentialStore, StoredCredentials};

    let path = std::env::temp_dir().join(format!("oc-oauth-{}.json", uuid::Uuid::new_v4()));
    let store = PersistentOAuthStore::at(path.clone());
    assert!(store.load().await.expect("首次读取").is_none());
    store
        .save(StoredCredentials::new(
            "client-1".to_owned(),
            None,
            vec!["mcp:tools".to_owned()],
            Some(1),
        ))
        .await
        .expect("写入凭据");
    let loaded = store.load().await.expect("读取凭据").expect("凭据存在");
    assert_eq!(loaded.client_id, "client-1");
    assert_eq!(loaded.granted_scopes, vec!["mcp:tools".to_owned()]);
    store.clear().await.expect("清除凭据");
    assert!(store.load().await.expect("清除后读取").is_none());
    let _ = std::fs::remove_file(path);
}

#[test]
fn capabilities_parse_presence_and_list_changed_flags() {
    let capabilities = McpServerCapabilities::from_value(&json!({
        "tools": {"listChanged": true},
        "resources": {},
        "prompts": {"listChanged": true}
    }));
    assert!(capabilities.tools);
    assert!(capabilities.tools_list_changed);
    assert!(capabilities.resources);
    assert!(!capabilities.resources_list_changed);
    assert!(capabilities.prompts);
    assert!(capabilities.prompts_list_changed);
    assert!(capabilities.any_list_changed());

    let none = McpServerCapabilities::from_value(&json!({}));
    assert!(!none.tools && !none.resources && !none.prompts);
    assert!(!none.any_list_changed());
}

#[test]
fn settings_validate_ranges() {
    assert!(McpSettings::default().validate().is_ok());

    let invalid_pages = McpSettings {
        max_list_pages: MAX_MCP_LIST_PAGES + 1,
        ..McpSettings::default()
    };
    assert!(invalid_pages.validate().is_err());
    let zero_pages = McpSettings {
        max_list_pages: 0,
        ..McpSettings::default()
    };
    assert!(zero_pages.validate().is_err());

    let invalid_bytes = McpSettings {
        resource_max_bytes: MIN_MCP_RESOURCE_MAX_BYTES - 1,
        ..McpSettings::default()
    };
    assert!(invalid_bytes.validate().is_err());
}
