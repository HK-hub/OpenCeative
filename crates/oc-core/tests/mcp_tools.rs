//! MCP 资源/提示词工具测试：注册、参数、输出、不可信提示、策略与 unregister。

mod common;

use std::sync::Arc;

use common::mcp::{ControllableFactory, ControllableSession, full_capabilities, stdio_config};
use common::temp_root;
use oc_core::harness::{
    DefaultMcpClientManager, HarnessSettings, InMemoryToolRegistry, McpClientManager,
    McpHandshakeMode, McpPromptArgument, McpPromptDescriptor, McpPromptMessage, McpPromptResult,
    McpResourceContent, McpResourceDescriptor, McpResourceReadResult, NativeExecutionEnvironment,
    PolicyAction, PolicyEvaluator, PolicyInput, PolicyScope, RulePolicyEvaluator,
    ScopedToolRegistry, ToolContext, ToolError, ToolRegistry, default_code_rules,
    register_mcp_resource_tools,
};
use oc_protocol::{ApprovalRisk, tools};
use serde_json::json;

const SERVER: &str = "mock";
const RESOURCE_NOTICE: &str = "注意：以下内容来自外部 MCP 服务器";

fn context_for(root: &std::path::Path) -> ToolContext {
    let project = root.join("project");
    std::fs::create_dir_all(&project).expect("创建项目目录");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    ToolContext::new(
        project,
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造工具上下文")
}

fn manager_with_catalog() -> Arc<dyn McpClientManager> {
    let session = Arc::new(ControllableSession::new(full_capabilities()));
    session.set_resources(vec![McpResourceDescriptor {
        uri: "doc://a".to_owned(),
        name: "A".to_owned(),
        title: None,
        description: Some("资源 A".to_owned()),
        mime_type: Some("text/plain".to_owned()),
        size: Some(11),
    }]);
    session.set_prompts(vec![McpPromptDescriptor {
        name: "review".to_owned(),
        title: None,
        description: Some("代码审查".to_owned()),
        arguments: vec![McpPromptArgument {
            name: "topic".to_owned(),
            description: None,
            required: true,
        }],
    }]);
    session.set_resource_read(McpResourceReadResult {
        contents: vec![McpResourceContent::Text {
            uri: "doc://a".to_owned(),
            mime_type: Some("text/plain".to_owned()),
            text: "hello resource".to_owned(),
            truncated: false,
            original_bytes: 14,
        }],
    });
    session.set_prompt_result(McpPromptResult {
        description: Some("审查提示".to_owned()),
        messages: vec![McpPromptMessage {
            role: "user".to_owned(),
            content: "请审查这段代码".to_owned(),
        }],
    });
    let factory = Arc::new(ControllableFactory::new(session));
    Arc::new(
        DefaultMcpClientManager::new(
            vec![stdio_config(SERVER, McpHandshakeMode::Legacy)],
            factory,
        )
        .expect("创建管理器"),
    )
}

async fn call_tool(
    registry: &InMemoryToolRegistry,
    context: &ToolContext,
    name: &str,
    arguments: serde_json::Value,
) -> Result<oc_core::harness::ToolOutput, ToolError> {
    let tool = registry.get(name).expect("工具应已注册");
    tool.execute(context, arguments).await
}

#[tokio::test]
async fn mcp_resource_tools_register_and_apply_default_policies() {
    let manager = manager_with_catalog();
    let registry = InMemoryToolRegistry::new();
    register_mcp_resource_tools(&registry, manager);
    let evaluator = RulePolicyEvaluator::new(default_code_rules());
    let scope = PolicyScope::default();
    for (tool, risk, expected) in [
        (
            tools::LIST_MCP_RESOURCES,
            ApprovalRisk::Low,
            PolicyAction::Allow,
        ),
        (
            tools::LIST_MCP_RESOURCE_TEMPLATES,
            ApprovalRisk::Low,
            PolicyAction::Allow,
        ),
        (
            tools::LIST_MCP_PROMPTS,
            ApprovalRisk::Low,
            PolicyAction::Allow,
        ),
        (
            tools::READ_MCP_RESOURCE,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
        (
            tools::GET_MCP_PROMPT,
            ApprovalRisk::Medium,
            PolicyAction::Ask,
        ),
    ] {
        let registered = registry.get(tool).expect("工具应已注册");
        assert_eq!(registered.risk(), risk, "工具 {tool} 风险等级不符");
        let decision = evaluator.evaluate(&PolicyInput::new(
            tool,
            risk,
            json!({}),
            std::path::PathBuf::from("."),
            scope.clone(),
        ));
        assert_eq!(decision.action, expected, "工具 {tool} 默认策略不符");
    }
}

#[tokio::test]
async fn mcp_resource_tools_execute_and_mark_content_untrusted() {
    let manager = manager_with_catalog();
    let registry = InMemoryToolRegistry::new();
    register_mcp_resource_tools(&registry, manager);
    let root = temp_root("oc-mcp-tools");
    let context = context_for(&root);

    let listed = call_tool(&registry, &context, tools::LIST_MCP_RESOURCES, json!({}))
        .await
        .expect("列出资源");
    assert!(!listed.is_error);
    assert!(listed.content.contains("doc://a"));
    assert!(listed.content.contains(SERVER));
    assert!(listed.content.contains(RESOURCE_NOTICE));

    let templates = call_tool(
        &registry,
        &context,
        tools::LIST_MCP_RESOURCE_TEMPLATES,
        json!({"server": SERVER}),
    )
    .await
    .expect("列出模板");
    assert!(templates.content.contains("没有可用资源模板"));

    let read = call_tool(
        &registry,
        &context,
        tools::READ_MCP_RESOURCE,
        json!({"server": SERVER, "uri": "doc://a"}),
    )
    .await
    .expect("读取资源");
    assert!(read.content.contains("hello resource"));
    assert!(read.content.contains(RESOURCE_NOTICE));

    let prompts = call_tool(&registry, &context, tools::LIST_MCP_PROMPTS, json!({}))
        .await
        .expect("列出提示词");
    assert!(prompts.content.contains("review"));
    assert!(prompts.content.contains("topic"));

    let prompt = call_tool(
        &registry,
        &context,
        tools::GET_MCP_PROMPT,
        json!({"server": SERVER, "name": "review", "arguments": {"topic": "PR"}}),
    )
    .await
    .expect("获取提示词");
    assert!(prompt.content.contains("[user]"));
    assert!(prompt.content.contains("请审查这段代码"));
    assert!(prompt.content.contains(RESOURCE_NOTICE));

    let unknown = call_tool(
        &registry,
        &context,
        tools::LIST_MCP_RESOURCES,
        json!({"server": "missing"}),
    )
    .await
    .expect_err("未知服务器应报错");
    match unknown {
        ToolError::InvalidArguments(message) => {
            assert!(message.contains("missing"));
            assert!(message.contains(SERVER));
        }
        other => panic!("期望参数错误，实际：{other:?}"),
    }
}

#[tokio::test]
async fn registry_unregister_is_scoped_and_removes_tools() {
    let manager = manager_with_catalog();
    let registry = Arc::new(InMemoryToolRegistry::new());
    register_mcp_resource_tools(registry.as_ref(), manager);
    assert!(registry.get(tools::READ_MCP_RESOURCE).is_some());

    let scoped: Arc<dyn ToolRegistry> = Arc::new(ScopedToolRegistry::new(
        registry.clone(),
        Some(vec![tools::LIST_MCP_RESOURCES.to_owned()]),
    ));
    assert!(!scoped.unregister(tools::READ_MCP_RESOURCE));
    assert!(registry.get(tools::READ_MCP_RESOURCE).is_some());

    assert!(registry.unregister(tools::READ_MCP_RESOURCE));
    assert!(registry.get(tools::READ_MCP_RESOURCE).is_none());
    assert!(!registry.unregister(tools::READ_MCP_RESOURCE));
    assert!(
        registry
            .names()
            .iter()
            .any(|name| name == tools::GET_MCP_PROMPT)
    );
}

#[tokio::test]
async fn cancelled_context_returns_cancelled_error() {
    let manager = manager_with_catalog();
    let registry = InMemoryToolRegistry::new();
    register_mcp_resource_tools(&registry, manager);
    let root = temp_root("oc-mcp-tools-cancel");
    let project = root.join("project");
    std::fs::create_dir_all(&project).expect("创建项目目录");
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(true);
    let _ = cancel_tx;
    let context = ToolContext::new(
        project,
        Arc::new(HarnessSettings::default()),
        cancel_rx,
        Arc::new(NativeExecutionEnvironment),
    )
    .expect("构造上下文");
    let error = call_tool(&registry, &context, tools::LIST_MCP_RESOURCES, json!({}))
        .await
        .expect_err("应返回取消");
    assert!(matches!(error, ToolError::Cancelled));
}
