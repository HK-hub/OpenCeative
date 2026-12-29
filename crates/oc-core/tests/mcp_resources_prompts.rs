//! MCP 资源/提示词协议适配测试：Legacy 通知、2026-07-28 订阅、映射与截断。

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::mcp::{MockCatalog, MockMode, RecordingSink, session_options, spawn_catalog_mock};
use oc_core::harness::{
    McpCatalogKind, McpError, McpHandshakeMode, McpResourceContent, McpSession, McpSessionOptions,
    RmcpSession,
};
use serde_json::json;

const RESOURCE_TEXT_LEN: usize = 1_500;
const RESOURCE_CAP_BYTES: usize = 1_024;

fn options(handshake: McpHandshakeMode, auto_refresh: bool) -> McpSessionOptions {
    let mut options = session_options(handshake, "opencreative-mcp-catalog-test");
    options.auto_refresh = auto_refresh;
    options.resource_max_bytes = RESOURCE_CAP_BYTES;
    options
}

fn cancel() -> oc_core::harness::CancelToken {
    tokio::sync::watch::channel(false).1
}

fn full_catalog() -> MockCatalog {
    let mut catalog = MockCatalog::with_full_capabilities(true);
    catalog.tools = vec![json!({
        "name": "echo",
        "description": "回显",
        "inputSchema": {"type": "object"}
    })];
    catalog.resources = vec![json!({
        "uri": "doc://a",
        "name": "A",
        "mimeType": "text/plain",
        "description": "资源 A"
    })];
    catalog.resource_templates = vec![json!({
        "uriTemplate": "doc://{id}",
        "name": "doc",
        "mimeType": "text/plain",
        "description": "模板"
    })];
    catalog.prompts = vec![json!({
        "name": "review",
        "description": "代码审查",
        "arguments": [{"name": "topic", "description": "主题", "required": true}]
    })];
    catalog.resource_contents.insert(
        "doc://a".to_owned(),
        json!({"contents": [
            {"uri": "doc://a", "mimeType": "text/plain", "text": "A".repeat(RESOURCE_TEXT_LEN)},
            {"uri": "doc://b", "mimeType": "application/octet-stream", "blob": "aGVsbG8="}
        ]}),
    );
    catalog.prompt_results.insert(
        "review".to_owned(),
        json!({
            "description": "审查提示",
            "messages": [
                {"role": "user", "content": {"type": "text", "text": "请审查代码"}},
                {"role": "assistant", "content": {"type": "image", "data": "aGVsbG8=", "mimeType": "image/png"}}
            ]
        }),
    );
    catalog
}

#[tokio::test]
async fn legacy_session_maps_resources_prompts_and_forwards_notifications() {
    let (reader, writer, control) = spawn_catalog_mock(MockMode::Legacy, full_catalog());
    let sink = Arc::new(RecordingSink::new());
    let session = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Legacy, true),
        sink.clone(),
    )
    .await
    .expect("连接 legacy mock");

    let resources = session.list_resources(cancel()).await.expect("资源列表");
    assert_eq!(resources.len(), 1);
    assert_eq!(resources[0].uri, "doc://a");
    assert_eq!(resources[0].mime_type.as_deref(), Some("text/plain"));

    let templates = session
        .list_resource_templates(cancel())
        .await
        .expect("模板列表");
    assert_eq!(templates.len(), 1);
    assert_eq!(templates[0].uri_template, "doc://{id}");

    let read = session
        .read_resource("doc://a".to_owned(), cancel())
        .await
        .expect("读取资源");
    assert_eq!(read.contents.len(), 2);
    match &read.contents[0] {
        McpResourceContent::Text {
            text,
            truncated,
            original_bytes,
            ..
        } => {
            assert!(*truncated);
            assert_eq!(*original_bytes, RESOURCE_TEXT_LEN);
            assert_eq!(text.len(), RESOURCE_CAP_BYTES);
        }
        other => panic!("期望文本资源，实际：{other:?}"),
    }
    match &read.contents[1] {
        McpResourceContent::Blob {
            mime_type,
            size_bytes,
            ..
        } => {
            assert_eq!(mime_type.as_deref(), Some("application/octet-stream"));
            assert_eq!(*size_bytes, 5);
        }
        other => panic!("期望二进制资源，实际：{other:?}"),
    }

    let prompts = session.list_prompts(cancel()).await.expect("提示词列表");
    assert_eq!(prompts.len(), 1);
    assert_eq!(prompts[0].arguments[0].name, "topic");
    assert!(prompts[0].arguments[0].required);

    let mut arguments = std::collections::BTreeMap::new();
    arguments.insert("topic".to_owned(), "PR".to_owned());
    let prompt = session
        .get_prompt("review".to_owned(), arguments, cancel())
        .await
        .expect("获取提示词");
    assert_eq!(prompt.messages.len(), 2);
    assert_eq!(prompt.messages[0].role, "user");
    assert_eq!(prompt.messages[0].content, "请审查代码");
    assert_eq!(prompt.messages[1].role, "assistant");
    assert!(prompt.messages[1].content.contains("[image: image/png"));

    control.notify("notifications/tools/list_changed");
    sink.wait_for(McpCatalogKind::Tools).await;
    control.notify("notifications/resources/list_changed");
    sink.wait_for(McpCatalogKind::Resources).await;
    control.notify("notifications/prompts/list_changed");
    sink.wait_for(McpCatalogKind::Prompts).await;
    session.close().await.expect("关闭会话");
}

#[tokio::test]
async fn capability_absent_lists_empty_and_reads_unsupported() {
    let (reader, writer, _control) =
        spawn_catalog_mock(MockMode::Legacy, MockCatalog::tools_only());
    let session = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Legacy, true),
        Arc::new(RecordingSink::new()),
    )
    .await
    .expect("连接 legacy mock");
    assert!(
        session
            .list_resources(cancel())
            .await
            .expect("列表")
            .is_empty()
    );
    assert!(
        session
            .list_resource_templates(cancel())
            .await
            .expect("模板")
            .is_empty()
    );
    assert!(matches!(
        session.read_resource("doc://a".to_owned(), cancel()).await,
        Err(McpError::Unsupported(_))
    ));
    assert!(
        session
            .list_prompts(cancel())
            .await
            .expect("提示词")
            .is_empty()
    );
    assert!(matches!(
        session
            .get_prompt("review".to_owned(), Default::default(), cancel())
            .await,
        Err(McpError::Unsupported(_))
    ));
}

#[tokio::test]
async fn modern_session_opens_filtered_subscription_and_reopens_after_close() {
    let (reader, writer, control) = spawn_catalog_mock(MockMode::Modern, full_catalog());
    let sink = Arc::new(RecordingSink::new());
    let session = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Modern, true),
        sink.clone(),
    )
    .await
    .expect("连接 modern mock");
    control.wait_for_listen(1).await;
    let filters = control.listen_filters();
    assert_eq!(
        filters[0],
        json!({
            "toolsListChanged": true,
            "resourcesListChanged": true,
            "promptsListChanged": true
        })
    );

    control.notify("notifications/tools/list_changed");
    sink.wait_for(McpCatalogKind::Tools).await;

    control.close_listen();
    control.wait_for_listen(2).await;
    // 重开成功后补偿失效三类目录，避免断流期间遗漏变化。
    sink.wait_for(McpCatalogKind::Resources).await;
    sink.wait_for(McpCatalogKind::Prompts).await;
    session.close().await.expect("关闭会话");
}

#[tokio::test]
async fn modern_refused_subscription_stops_retrying_and_does_not_block_tools() {
    let mut catalog = full_catalog();
    catalog.refuse_listen = true;
    let (reader, writer, control) = spawn_catalog_mock(MockMode::Modern, catalog);
    let sink = Arc::new(RecordingSink::new());
    let session = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Modern, true),
        sink.clone(),
    )
    .await
    .expect("连接 modern mock");
    let tools = session.list_tools().await.expect("工具列表");
    assert_eq!(tools.len(), 1);
    control.wait_for_method("subscriptions/listen", 1).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(control.method_count("subscriptions/listen"), 1);
    assert!(sink.events().is_empty());
    session.close().await.expect("关闭会话");
}

#[tokio::test]
async fn auto_refresh_false_skips_subscription_and_legacy_notifications() {
    let (reader, writer, control) = spawn_catalog_mock(MockMode::Modern, full_catalog());
    let sink = Arc::new(RecordingSink::new());
    let session = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Modern, false),
        sink.clone(),
    )
    .await
    .expect("连接 modern mock");
    let tools = session.list_tools().await.expect("工具列表");
    assert_eq!(tools.len(), 1);
    assert_eq!(control.method_count("subscriptions/listen"), 0);
    session.close().await.expect("关闭会话");

    let (reader, writer, control) = spawn_catalog_mock(MockMode::Legacy, full_catalog());
    let legacy_sink = Arc::new(RecordingSink::new());
    let legacy = RmcpSession::connect_io(
        reader,
        writer,
        options(McpHandshakeMode::Legacy, false),
        legacy_sink.clone(),
    )
    .await
    .expect("连接 legacy mock");
    control.notify("notifications/tools/list_changed");
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(legacy_sink.events().is_empty());
    legacy.close().await.expect("关闭会话");
}
