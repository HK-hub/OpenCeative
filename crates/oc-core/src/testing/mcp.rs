//! MCP 白盒单元测试：能力解析与设置校验。

use serde_json::json;

use crate::harness::mcp::{
    MAX_MCP_LIST_PAGES, MIN_MCP_RESOURCE_MAX_BYTES, McpServerCapabilities, McpSettings,
};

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
