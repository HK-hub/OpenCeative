//! Provider P2：多模态内容块、原生 Web Search 与 Responses 缓存保留映射。

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::stream;
use oc_core::harness::{
    AnthropicConfig, AnthropicMessagesProvider, ByteStream, CancelToken, ChatContentPart,
    ChatMessage, ChatProvider, ChatRequest, HttpTransport, OpenAiChatConfig, OpenAiChatProvider,
    OpenAiResponsesConfig, OpenAiResponsesProvider, PromptCachePlan, ProviderFuture,
    ProviderToolCall, TransportError, TransportRequest, TransportResponse,
};
use serde_json::{Value, json};

type Recorded = Arc<Mutex<Option<TransportRequest>>>;

struct EmptyTransport {
    recorded: Recorded,
}

impl HttpTransport for EmptyTransport {
    fn send(
        &self,
        request: TransportRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        *self
            .recorded
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(request);
        let body: ByteStream = Box::pin(stream::iter(Vec::<Result<Bytes, TransportError>>::new()));
        Box::pin(async move {
            Ok(TransportResponse {
                status: 200,
                headers: Default::default(),
                body,
            })
        })
    }
}

fn multimodal_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![
            ChatMessage::system("系统提示"),
            ChatMessage::user_parts(vec![
                ChatContentPart::text("请看附件"),
                ChatContentPart::image(
                    "data:image/png;base64,AAAA",
                    Some(oc_core::harness::ImageDetail::High),
                ),
                ChatContentPart::File {
                    name: Some("notes.pdf".to_owned()),
                    mime_type: "application/pdf".to_owned(),
                    data_base64: "BBBB".to_owned(),
                },
            ]),
        ],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: Some(PromptCachePlan {
            key: Some("cache-key".to_owned()),
            stable_prefix: true,
        }),
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn body(recorded: &Recorded) -> Value {
    recorded
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|request| request.body.clone())
        .expect("应记录请求体")
}

#[tokio::test]
async fn openai_chat_maps_multimodal_image_and_native_search() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key")
            .with_base_url("http://localhost:1/v1")
            .with_native_web_search(true),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Chat 适配器");
    let mut request = multimodal_request("gpt-4o");
    request.messages[1].content.truncate(2);
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider.stream(request, rx).await.expect("Chat 请求映射");
    let value = body(&recorded);
    assert_eq!(value["messages"][1]["content"][0]["type"], "text");
    assert_eq!(value["messages"][1]["content"][1]["type"], "image_url");
    assert_eq!(
        value["messages"][1]["content"][1]["image_url"]["detail"],
        "high"
    );
    assert_eq!(value["web_search_options"], json!({}));
}

#[tokio::test]
async fn openai_chat_rejects_inline_file_block() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(EmptyTransport { recorded }),
    )
    .expect("创建 Chat 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = provider
        .stream(multimodal_request("gpt-4o"), rx)
        .await
        .err()
        .expect("内联文件必须被拒绝");
    assert!(error.to_string().contains("内联文件块"));
}

fn tool_multimodal_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![
            ChatMessage::assistant(
                None,
                vec![ProviderToolCall {
                    id: "call-1".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: r#"{"path":"image.png"}"#.to_owned(),
                }],
            ),
            ChatMessage::tool_parts(
                "call-1",
                vec![
                    ChatContentPart::text("已读取图片：image.png"),
                    ChatContentPart::image("data:image/png;base64,AAAA", None),
                ],
            ),
        ],
        tools: Vec::new(),
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

#[tokio::test]
async fn anthropic_maps_multimodal_tool_result_content_blocks() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Anthropic 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(tool_multimodal_request("claude-test"), rx)
        .await
        .expect("Anthropic 请求映射");
    let value = body(&recorded);
    let tool_result = &value["messages"][1]["content"][0];
    assert_eq!(tool_result["type"], "tool_result");
    assert_eq!(tool_result["tool_use_id"], "call-1");
    assert_eq!(tool_result["content"][0]["type"], "text");
    assert_eq!(tool_result["content"][1]["type"], "image");
    assert_eq!(tool_result["content"][1]["source"]["type"], "base64");
}

#[tokio::test]
async fn openai_responses_maps_multimodal_tool_output_array() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Responses 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(tool_multimodal_request("gpt-5"), rx)
        .await
        .expect("Responses 请求映射");
    let value = body(&recorded);
    let output = value["input"]
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item["type"] == "function_call_output")
        })
        .expect("应包含 function_call_output");
    assert_eq!(output["call_id"], "call-1");
    assert_eq!(output["output"][0]["type"], "input_text");
    assert_eq!(output["output"][1]["type"], "input_image");
}

#[tokio::test]
async fn openai_chat_degrades_multimodal_tool_result_to_user_attachment_message() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Chat 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(tool_multimodal_request("gpt-4o"), rx)
        .await
        .expect("Chat 请求映射");
    let value = body(&recorded);
    let messages = value["messages"].as_array().expect("messages 应为数组");
    assert_eq!(messages[1]["role"], "tool");
    assert_eq!(messages[1]["tool_call_id"], "call-1");
    assert_eq!(messages[2]["role"], "user");
    assert_eq!(messages[2]["content"][0]["type"], "text");
    assert_eq!(messages[2]["content"][1]["type"], "image_url");
}

#[tokio::test]
async fn openai_responses_maps_multimodal_native_search_and_cache_retention() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key")
            .with_base_url("http://localhost:1/v1")
            .with_native_web_search(true)
            .with_prompt_cache_retention(Some("24h".to_owned())),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Responses 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(multimodal_request("gpt-4.1"), rx)
        .await
        .expect("Responses 请求映射");
    let value = body(&recorded);
    let content = value["input"][0]["content"]
        .as_array()
        .expect("content 数组");
    assert_eq!(content[0]["type"], "input_text");
    assert_eq!(content[1]["type"], "input_image");
    assert_eq!(content[2]["type"], "input_file");
    assert!(
        content[2]["file_data"]
            .as_str()
            .is_some_and(|data| data.starts_with("data:application/pdf;base64,"))
    );
    assert!(
        value["tools"]
            .as_array()
            .is_some_and(|tools| tools.iter().any(|tool| tool["type"] == "web_search"))
    );
    assert!(
        value["include"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item == "web_search_call.results"))
    );
    assert_eq!(value["prompt_cache_key"], "cache-key");
    assert_eq!(value["prompt_cache_retention"], "24h");
}

#[tokio::test]
async fn anthropic_maps_multimodal_blocks_and_native_search() {
    let recorded: Recorded = Arc::new(Mutex::new(None));
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key")
            .with_base_url("http://localhost:1")
            .with_native_web_search(true),
        Arc::new(EmptyTransport {
            recorded: Arc::clone(&recorded),
        }),
    )
    .expect("创建 Anthropic 适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(multimodal_request("claude-sonnet-4-5"), rx)
        .await
        .expect("Anthropic 请求映射");
    let value = body(&recorded);
    assert_eq!(value["tools"][0]["type"], "web_search_20250305");
    let content = value["messages"][0]["content"]
        .as_array()
        .expect("content 数组");
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "image");
    assert_eq!(content[1]["source"]["type"], "base64");
    assert_eq!(content[1]["source"]["media_type"], "image/png");
    assert_eq!(content[2]["type"], "document");
    assert_eq!(content[2]["source"]["media_type"], "application/pdf");
    assert_eq!(content[2]["title"], "notes.pdf");
}
