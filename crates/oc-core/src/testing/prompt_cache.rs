//! Prompt Cache 策略白盒测试：稳定键、能力门控与禁用策略。

use crate::harness::context::{
    DefaultPromptCacheStrategy, DisabledPromptCacheStrategy, PromptCacheRequest,
    PromptCacheStrategy,
};
use crate::harness::provider::ToolDefinition;

fn tool(name: &str) -> ToolDefinition {
    ToolDefinition {
        name: name.to_owned(),
        description: "读取文件".to_owned(),
        parameters: serde_json::json!({"type": "object"}),
    }
}

fn request<'a>(
    model: &'a str,
    system_prompt: &'a str,
    tools: &'a [ToolDefinition],
    supports_prompt_cache: bool,
) -> PromptCacheRequest<'a> {
    PromptCacheRequest {
        model,
        system_prompt,
        tools,
        supports_prompt_cache,
    }
}

#[test]
fn default_strategy_builds_stable_bounded_prefix_key() {
    let strategy = DefaultPromptCacheStrategy;
    let tools = vec![tool("read_file")];
    let first = strategy
        .plan(&request("model-a", "系统", &tools, true))
        .expect("支持缓存时应生成计划");
    let second = strategy
        .plan(&request("model-a", "系统", &tools, true))
        .expect("相同前缀应生成计划");
    assert_eq!(first, second);
    let key = first.key.expect("应包含稳定键");
    assert!(key.starts_with("opencreative:"));
    assert_eq!(key.len(), 45);
    assert!(first.stable_prefix);

    let changed = strategy
        .plan(&request("model-a", "系统", &[tool("write_file")], true))
        .expect("不同工具应生成计划");
    assert_ne!(Some(key), changed.key);
}

#[test]
fn unsupported_or_disabled_strategy_returns_no_plan() {
    let tools = vec![tool("read_file")];
    assert!(
        DefaultPromptCacheStrategy
            .plan(&request("model-a", "系统", &tools, false))
            .is_none()
    );
    assert!(
        DisabledPromptCacheStrategy
            .plan(&request("model-a", "系统", &tools, true))
            .is_none()
    );
    assert!(
        DefaultPromptCacheStrategy
            .plan(&request("model-a", "", &[], true))
            .is_none()
    );
}
