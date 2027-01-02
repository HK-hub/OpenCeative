//! 验证三种 Provider 协议适配器的请求映射、SSE 归一化与错误分类。

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use futures_util::{StreamExt, stream};
use oc_core::harness::{
    AnthropicConfig, AnthropicMessagesProvider, ByteStream, CancelToken, ChatMessage, ChatProvider,
    ChatRequest, HttpTransport, OpenAiChatConfig, OpenAiChatProvider, OpenAiResponsesConfig,
    OpenAiResponsesProvider, PromptCachePlan, ProviderError, ProviderEvent, ProviderFuture,
    ProviderToolCall, TokenCountSource, TokenUsage, ToolDefinition, TransportError,
    TransportRequest, TransportResponse,
};
use serde_json::{Value, json};

type RecordedRequest = Arc<Mutex<Option<TransportRequest>>>;

struct MockTransport {
    body: String,
    status: u16,
    recorded: Option<RecordedRequest>,
}

impl HttpTransport for MockTransport {
    fn send(
        &self,
        request: TransportRequest,
        _cancel: CancelToken,
    ) -> ProviderFuture<'_, Result<TransportResponse, TransportError>> {
        if let Some(recorded) = &self.recorded {
            *recorded
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(request);
        }
        let chunks: Vec<Result<Bytes, TransportError>> = self
            .body
            .as_bytes()
            .chunks(16)
            .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
            .collect();
        let body: ByteStream = Box::pin(stream::iter(chunks));
        let status = self.status;
        Box::pin(async move {
            Ok(TransportResponse {
                status,
                headers: Default::default(),
                body,
            })
        })
    }
}

fn sample_request(model: &str) -> ChatRequest {
    ChatRequest {
        model: model.to_owned(),
        messages: vec![
            ChatMessage::system("系统提示"),
            ChatMessage::user("读取文件"),
            ChatMessage::assistant(
                None,
                vec![ProviderToolCall {
                    id: "call_1".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: r#"{"path":"a.txt"}"#.to_owned(),
                }],
            ),
            ChatMessage::tool("call_1", "文件内容"),
        ],
        tools: vec![ToolDefinition {
            name: "read_file".to_owned(),
            description: "读取文件".to_owned(),
            parameters: json!({"type": "object"}),
        }],
        structured_output: None,
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    }
}

fn cached_sample_request(model: &str) -> ChatRequest {
    let mut request = sample_request(model);
    request.prompt_cache = Some(PromptCachePlan {
        key: Some("opencreative:test-cache-key".to_owned()),
        stable_prefix: true,
    });
    request
}

fn recorded_body(recorded: &RecordedRequest) -> Value {
    recorded
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|request| request.body.clone())
        .expect("应记录请求体")
}

fn recorded_request(recorded: &RecordedRequest) -> TransportRequest {
    recorded
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .expect("应记录请求")
}

fn sse_body(frames: &[Value]) -> String {
    let mut body = String::new();
    for frame in frames {
        body.push_str("data: ");
        body.push_str(&frame.to_string());
        body.push_str("\n\n");
    }
    body
}

#[tokio::test]
async fn openai_chat_request_maps_messages_tools_and_tool_calls() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: "data: [DONE]\n\n".to_owned(),
            status: 200,
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(cached_sample_request("test-model"), cancel_rx)
        .await
        .expect("请求映射成功");
    let value = recorded_body(&recorded);
    assert_eq!(value["model"], "test-model");
    assert_eq!(value["stream"], true);
    assert_eq!(value["messages"][0]["role"], "system");
    assert_eq!(value["messages"][2]["tool_calls"][0]["type"], "function");
    assert_eq!(value["messages"][3]["tool_call_id"], "call_1");
    assert_eq!(value["tools"][0]["function"]["name"], "read_file");
    assert_eq!(value["prompt_cache_key"], "opencreative:test-cache-key");
    assert_eq!(value["stream_options"]["include_usage"], true);
}

#[tokio::test]
async fn openai_chat_count_tokens_uses_local_tokenizer() {
    let provider = OpenAiChatProvider::new(OpenAiChatConfig::new("test-key")).expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let count = provider
        .count_tokens(sample_request("gpt-4o-mini"), cancel_rx)
        .await
        .expect("本地 token 计数");
    assert!(count.input_tokens > 0);
    assert_eq!(count.source, TokenCountSource::LocalTokenizer);
}

#[tokio::test]
async fn openai_chat_stream_accumulates_text_tool_calls_and_usage() {
    let frames = [
        json!({"choices":[{"delta":{"role":"assistant","content":"你"}}]}),
        json!({"choices":[{"delta":{"content":"好"}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_1","function":{"name":"read_file","arguments":"{\"path\":"}}]}}]}),
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}),
        json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":4}}}),
    ];
    let mut body = sse_body(&frames);
    body.push_str("data: [DONE]\n\n");
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body,
            status: 200,
            recorded: None,
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let response = provider
        .complete(sample_request("gpt-4o-mini"), cancel_rx)
        .await
        .expect("响应应成功聚合");
    assert_eq!(response.content.as_deref(), Some("你好"));
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].id, "call_1");
    assert_eq!(response.tool_calls[0].name, "read_file");
    assert_eq!(response.tool_calls[0].arguments, r#"{"path":"a.txt"}"#);
    assert_eq!(
        response.usage,
        TokenUsage {
            input_tokens: 10,
            output_tokens: 5,
            cache_read_tokens: 4,
            cache_write_tokens: 0,
        }
    );
}

#[tokio::test]
async fn openai_chat_maps_rate_limit_status() {
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: r#"{"error":{"message":"slow down"}}"#.to_owned(),
            status: 429,
            recorded: None,
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let error = provider
        .stream(
            ChatRequest {
                model: "gpt-4o-mini".to_owned(),
                messages: Vec::new(),
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: None,
                reasoning_effort: None,
            },
            cancel_rx,
        )
        .await
        .err()
        .expect("429 必须失败");
    assert!(matches!(error, ProviderError::RateLimited { .. }));
}

#[tokio::test]
async fn openai_responses_request_maps_messages_tools_and_instructions() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: String::new(),
            status: 200,
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(cached_sample_request("gpt-4.1"), cancel_rx)
        .await
        .expect("请求映射成功");
    let value = recorded_body(&recorded);
    assert_eq!(value["model"], "gpt-4.1");
    assert_eq!(value["instructions"], "系统提示");
    assert_eq!(value["stream"], true);
    assert_eq!(value["input"][1]["type"], "function_call");
    assert_eq!(value["input"][2]["type"], "function_call_output");
    assert_eq!(value["tools"][0]["name"], "read_file");
    assert_eq!(value["prompt_cache_key"], "opencreative:test-cache-key");
}

#[tokio::test]
async fn openai_responses_stream_emits_text_tool_calls_usage_and_completion() {
    let frames = [
        json!({"type":"response.created"}),
        json!({"type":"response.output_text.delta","delta":"你"}),
        json!({"type":"response.output_text.delta","delta":"好"}),
        json!({"type":"response.output_item.added","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":""}}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"{\"path\":"}),
        json!({"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"\"a.txt\"}"}),
        json!({"type":"response.output_item.done","output_index":0,"item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{\"path\":\"a.txt\"}"}}),
        json!({"type":"response.completed","response":{"usage":{"input_tokens":8,"output_tokens":4,"input_tokens_details":{"cached_tokens":3,"cache_write_tokens":2}}}}),
    ];
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: sse_body(&frames),
            status: 200,
            recorded: None,
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let mut stream = provider
        .stream(sample_request("gpt-4.1"), cancel_rx)
        .await
        .expect("事件流应建立");
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut usage = None;
    let mut completed = false;
    while let Some(event) = stream.next().await {
        match event.expect("事件解析成功") {
            ProviderEvent::TextDelta { delta } => text.push_str(&delta),
            ProviderEvent::ToolCallCompleted { call, .. } => calls.push(call),
            ProviderEvent::UsageReported { usage: reported } => usage = Some(reported),
            ProviderEvent::ResponseCompleted { .. } => completed = true,
            _ => {}
        }
    }
    assert_eq!(text, "你好");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].arguments, r#"{"path":"a.txt"}"#);
    assert_eq!(usage.expect("用量事件").input_tokens, 8);
    assert_eq!(usage.expect("用量事件").cache_read_tokens, 3);
    assert_eq!(usage.expect("用量事件").cache_write_tokens, 2);
    assert!(completed);
}

#[tokio::test]
async fn anthropic_request_maps_system_messages_tools_and_tool_results() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(MockTransport {
            body: String::new(),
            status: 200,
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let _stream = provider
        .stream(cached_sample_request("claude-sonnet-4-5"), cancel_rx)
        .await
        .expect("请求映射成功");
    let value = recorded_body(&recorded);
    assert_eq!(value["model"], "claude-sonnet-4-5");
    assert_eq!(value["system"][0]["text"], "系统提示");
    assert_eq!(value["system"][0]["cache_control"]["type"], "ephemeral");
    assert_eq!(value["max_tokens"], 4096);
    assert_eq!(value["messages"][1]["content"][0]["type"], "tool_use");
    assert_eq!(value["messages"][2]["content"][0]["type"], "tool_result");
    assert_eq!(value["tools"][0]["input_schema"]["type"], "object");
    assert_eq!(value["tools"][0]["cache_control"]["type"], "ephemeral");
}

#[tokio::test]
async fn anthropic_count_tokens_uses_official_minimal_endpoint() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(MockTransport {
            body: r#"{"input_tokens":123}"#.to_owned(),
            status: 200,
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let count = provider
        .count_tokens(sample_request("claude-sonnet-4-5"), cancel_rx)
        .await
        .expect("官方 token count");
    assert_eq!(count.input_tokens, 123);
    assert_eq!(count.source, TokenCountSource::ProviderApi);

    let request = recorded_request(&recorded);
    assert!(request.url.ends_with("/v1/messages/count_tokens"));
    let body = request.body.expect("请求体");
    assert!(body.get("stream").is_none());
    assert!(body.get("max_tokens").is_none());
    assert!(body.get("output_config").is_none());
}

#[tokio::test]
async fn anthropic_stream_emits_text_tool_calls_and_usage() {
    let frames = [
        json!({"type":"message_start","message":{"usage":{"input_tokens":12,"cache_read_input_tokens":5,"cache_creation":{"ephemeral_5m_input_tokens":2,"ephemeral_1h_input_tokens":1}}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"你好"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","id":"toolu_1","name":"read_file","input":{}}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":"}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"a.txt\"}"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":6}}),
        json!({"type":"message_stop"}),
    ];
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(MockTransport {
            body: sse_body(&frames),
            status: 200,
            recorded: None,
        }),
    )
    .expect("创建适配器");
    let (_cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    let mut stream = provider
        .stream(sample_request("claude-sonnet-4-5"), cancel_rx)
        .await
        .expect("事件流应建立");
    let mut text = String::new();
    let mut calls = Vec::new();
    let mut usage = None;
    let mut completed = false;
    while let Some(event) = stream.next().await {
        match event.expect("事件解析成功") {
            ProviderEvent::TextDelta { delta } => text.push_str(&delta),
            ProviderEvent::ToolCallCompleted { call, .. } => calls.push(call),
            ProviderEvent::UsageReported { usage: reported } => usage = Some(reported),
            ProviderEvent::ResponseCompleted { .. } => completed = true,
            _ => {}
        }
    }
    assert_eq!(text, "你好");
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].id, "toolu_1");
    assert_eq!(calls[0].arguments, r#"{"path":"a.txt"}"#);
    let usage = usage.expect("用量事件");
    assert_eq!(usage.input_tokens, 20);
    assert_eq!(usage.output_tokens, 6);
    assert_eq!(usage.cache_read_tokens, 5);
    assert_eq!(usage.cache_write_tokens, 3);
    assert!(completed);
}
