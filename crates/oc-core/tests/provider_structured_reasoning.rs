//! 结构化输出、reasoning 透传与 Driver 历史回传契约测试。

mod common;

use std::sync::{Arc, Mutex};

use bytes::Bytes;
use common::{TEST_AUTH_TOKEN, initialized_state, setup_session, temp_root};
use futures_util::{StreamExt, stream};
use oc_core::CoreService;
use oc_core::harness::{
    AnthropicConfig, AnthropicMessagesProvider, ByteStream, CancelToken, ChatMessage, ChatProvider,
    ChatRequest, ChatResponse, HttpTransport, MockProvider, OpenAiChatConfig, OpenAiChatProvider,
    OpenAiResponsesConfig, OpenAiResponsesProvider, ProviderError, ProviderFuture,
    ProviderToolCall, ReasoningBlock, StructuredOutputSpec, TokenUsage, TransportError,
    TransportRequest, TransportResponse,
};
use oc_protocol::{
    RequestId, RpcRequest, TurnResultStatus, TurnStartParams, TurnStartResult, methods, tools,
};
use serde_json::{Value, json};

type RecordedRequest = Arc<Mutex<Option<TransportRequest>>>;

struct MockTransport {
    body: String,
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
        Box::pin(async move {
            Ok(TransportResponse {
                status: 200,
                headers: Default::default(),
                body,
            })
        })
    }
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

fn answer_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"answer": {"type": "integer"}},
        "required": ["answer"],
        "additionalProperties": false
    })
}

fn recorded_body(recorded: &RecordedRequest) -> Value {
    recorded
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .as_ref()
        .and_then(|request| request.body.clone())
        .expect("应记录请求体")
}

#[tokio::test]
async fn openai_chat_maps_structured_output_and_replays_reasoning() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let frames = [
        json!({"choices":[{"delta":{"reasoning_content":"思考"}}]}),
        json!({"choices":[{"delta":{"content":"{\"answer\":42}"}}]}),
        json!({"choices":[],"usage":{"prompt_tokens":10,"completion_tokens":5}}),
    ];
    let mut body = sse_body(&frames);
    body.push_str("data: [DONE]\n\n");
    let provider = OpenAiChatProvider::with_transport(
        OpenAiChatConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body,
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let request = ChatRequest {
        model: "gpt-4o-mini".to_owned(),
        messages: vec![
            ChatMessage::user("回答"),
            ChatMessage::assistant_with_reasoning(
                Some("旧回答".to_owned()),
                Vec::new(),
                vec![ReasoningBlock::text("旧思考")],
            ),
        ],
        tools: Vec::new(),
        structured_output: Some(StructuredOutputSpec::strict(
            "answer_schema",
            answer_schema(),
        )),
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let response = provider.complete(request, rx).await.expect("结构化响应");
    assert_eq!(response.structured_output, Some(json!({"answer": 42})));
    assert_eq!(response.reasoning.len(), 1);
    assert_eq!(response.reasoning[0].text, "思考");

    let wire = recorded_body(&recorded);
    assert_eq!(wire["response_format"]["type"], "json_schema");
    assert_eq!(
        wire["response_format"]["json_schema"]["name"],
        "answer_schema"
    );
    assert_eq!(wire["response_format"]["json_schema"]["strict"], true);
    assert_eq!(
        wire["messages"][1]["reasoning_content"],
        json!("旧思考"),
        "历史 reasoning 必须原样回传"
    );
}

#[tokio::test]
async fn openai_responses_maps_structured_output_and_reasoning_roundtrip() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let frames = [
        json!({"type":"response.output_item.added","output_index":0,"item":{"type":"reasoning","id":"rs_2","summary":[]}}),
        json!({"type":"response.reasoning_summary_text.delta","output_index":0,"item_id":"rs_2","delta":"思考"}),
        json!({"type":"response.reasoning_summary_text.delta","output_index":0,"item_id":"rs_2","delta":"完成"}),
        json!({"type":"response.output_item.done","output_index":0,"item":{"type":"reasoning","id":"rs_2","summary":[{"type":"summary_text","text":"思考完成"}],"encrypted_content":"enc_2"}}),
        json!({"type":"response.output_text.delta","output_index":1,"delta":"{\"answer\":7}"}),
        json!({"type":"response.completed","response":{"output":[],"usage":{"input_tokens":8,"output_tokens":4}}}),
    ];
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: sse_body(&frames),
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let request = ChatRequest {
        model: "gpt-4.1".to_owned(),
        messages: vec![
            ChatMessage::user("回答"),
            ChatMessage::assistant_with_reasoning(
                Some("旧回答".to_owned()),
                Vec::new(),
                vec![
                    ReasoningBlock::text("旧计划")
                        .with_provider_item_id("rs_1")
                        .with_encrypted_content("enc_1"),
                ],
            ),
        ],
        tools: Vec::new(),
        structured_output: Some(StructuredOutputSpec::strict(
            "answer_schema",
            answer_schema(),
        )),
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let response = provider.complete(request, rx).await.expect("结构化响应");
    assert_eq!(response.structured_output, Some(json!({"answer": 7})));
    assert_eq!(response.reasoning.len(), 1);
    assert_eq!(response.reasoning[0].text, "思考完成");
    assert_eq!(
        response.reasoning[0].provider_item_id.as_deref(),
        Some("rs_2")
    );
    assert_eq!(
        response.reasoning[0].encrypted_content.as_deref(),
        Some("enc_2")
    );

    let wire = recorded_body(&recorded);
    assert_eq!(wire["text"]["format"]["type"], "json_schema");
    assert_eq!(wire["text"]["format"]["name"], "answer_schema");
    assert_eq!(wire["include"], json!(["reasoning.encrypted_content"]));
    let reasoning_item = &wire["input"][1];
    assert_eq!(reasoning_item["type"], "reasoning");
    assert_eq!(reasoning_item["id"], "rs_1");
    assert_eq!(reasoning_item["summary"][0]["text"], "旧计划");
    assert_eq!(reasoning_item["encrypted_content"], "enc_1");
}

#[tokio::test]
async fn anthropic_maps_structured_output_and_reasoning_roundtrip() {
    let recorded: RecordedRequest = Arc::new(Mutex::new(None));
    let frames = [
        json!({"type":"message_start","message":{"usage":{"input_tokens":12}}}),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"思考"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig_2"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"content_block_start","index":1,"content_block":{"type":"redacted_thinking","data":"blob_2"}}),
        json!({"type":"content_block_stop","index":1}),
        json!({"type":"content_block_start","index":2,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":2,"delta":{"type":"text_delta","text":"{\"answer\":9}"}}),
        json!({"type":"content_block_stop","index":2}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":6}}),
        json!({"type":"message_stop"}),
    ];
    let provider = AnthropicMessagesProvider::with_transport(
        AnthropicConfig::new("test-key").with_base_url("http://localhost:1"),
        Arc::new(MockTransport {
            body: sse_body(&frames),
            recorded: Some(Arc::clone(&recorded)),
        }),
    )
    .expect("创建适配器");
    let request = ChatRequest {
        model: "claude-sonnet-4-5".to_owned(),
        messages: vec![
            ChatMessage::user("回答"),
            ChatMessage::assistant_with_reasoning(
                None,
                Vec::new(),
                vec![
                    ReasoningBlock::text("旧思考").with_signature("sig_1"),
                    ReasoningBlock::redacted("blob_1"),
                ],
            ),
        ],
        tools: Vec::new(),
        structured_output: Some(StructuredOutputSpec::strict(
            "answer_schema",
            answer_schema(),
        )),
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let response = provider.complete(request, rx).await.expect("结构化响应");
    assert_eq!(response.structured_output, Some(json!({"answer": 9})));
    assert_eq!(response.reasoning.len(), 2);
    assert_eq!(response.reasoning[0].text, "思考");
    assert_eq!(response.reasoning[0].signature.as_deref(), Some("sig_2"));
    assert_eq!(
        response.reasoning[1].encrypted_content.as_deref(),
        Some("blob_2")
    );

    let wire = recorded_body(&recorded);
    assert_eq!(wire["output_config"]["format"]["type"], "json_schema");
    let blocks = wire["messages"][1]["content"]
        .as_array()
        .expect("assistant blocks");
    assert_eq!(blocks[0]["type"], "thinking");
    assert_eq!(blocks[0]["signature"], "sig_1");
    assert_eq!(blocks[1]["type"], "redacted_thinking");
    assert_eq!(blocks[1]["data"], "blob_1");
}

#[tokio::test]
async fn structured_output_schema_mismatch_is_rejected() {
    let provider = MockProvider::new(vec![ChatResponse {
        content: Some(r#"{"answer":"wrong"}"#.to_owned()),
        ..ChatResponse::default()
    }]);
    let request = ChatRequest {
        model: "gpt-4o-mini".to_owned(),
        messages: vec![ChatMessage::user("回答")],
        tools: Vec::new(),
        structured_output: Some(StructuredOutputSpec::strict(
            "answer_schema",
            answer_schema(),
        )),
        prompt_cache: None,
        max_output_tokens: None,
        reasoning_effort: None,
    };
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let error = provider
        .complete(request, rx)
        .await
        .expect_err("非法结果必须拒绝");
    assert!(matches!(error, ProviderError::Protocol(_)));
}

#[tokio::test]
async fn driver_persists_and_reprojects_reasoning_history() {
    let root = temp_root("opencreative-reasoning-history");
    std::fs::create_dir_all(root.join("project")).expect("创建项目目录");
    std::fs::write(root.join("project").join("a.txt"), "hello").expect("写入测试文件");
    let (repositories, session_id) = setup_session(&root).await;
    let claim = repositories
        .controllers
        .claim_controller(&session_id, "client-a")
        .await
        .expect("申请 controller");
    let lease_epoch = claim.controller.expect("租约").lease_epoch;

    let provider = Arc::new(MockProvider::new(vec![
        ChatResponse {
            content: Some(String::new()),
            reasoning: vec![
                ReasoningBlock::text("先读取文件")
                    .with_provider_item_id("rs_1")
                    .with_encrypted_content("enc_1"),
            ],
            tool_calls: vec![ProviderToolCall {
                id: "call_1".to_owned(),
                name: tools::READ_FILE.to_owned(),
                arguments: r#"{"path":"a.txt"}"#.to_owned(),
            }],
            usage: TokenUsage {
                input_tokens: 20,
                output_tokens: 10,
                cache_read_tokens: 0,
                cache_write_tokens: 0,
            },
            structured_output: None,
            finish_reason: None,
        },
        ChatResponse {
            content: Some("完成".to_owned()),
            reasoning: vec![ReasoningBlock::text("总结结果")],
            ..ChatResponse::default()
        },
    ]));
    let service = CoreService::with_provider(
        repositories.clone(),
        TEST_AUTH_TOKEN,
        "0.1.0",
        provider.clone() as Arc<dyn ChatProvider>,
    )
    .expect("创建 CoreService");
    let mut state = initialized_state(&service).await;
    let response = service
        .handle(
            &mut state,
            RpcRequest::from_params(
                RequestId::Integer(1),
                methods::TURN_START,
                &TurnStartParams {
                    attachments: Vec::new(),
                    session_id: session_id.clone(),
                    client_id: "client-a".to_owned(),
                    lease_epoch,
                    prompt: "读取文件".to_owned(),
                },
            )
            .expect("turn.start"),
        )
        .await;
    let result: TurnStartResult =
        serde_json::from_value(response.result.expect("turn 成功")).expect("解析结果");
    assert_eq!(result.status, TurnResultStatus::Completed);

    let requests = provider.recorded_requests();
    assert_eq!(requests.len(), 2);
    let assistant = requests[1]
        .messages
        .iter()
        .find(|message| message.reasoning_text().as_deref() == Some("先读取文件"))
        .expect("第二轮应回传首轮 reasoning");
    assert_eq!(
        assistant.reasoning[0].encrypted_content.as_deref(),
        Some("enc_1")
    );
    let messages = repositories
        .messages
        .list_messages(&session_id)
        .await
        .expect("读取消息");
    assert!(messages.iter().any(|message| !message.reasoning.is_empty()));
}

#[tokio::test]
async fn reasoning_stream_events_keep_indices_and_completion_order() {
    let frames = [
        json!({"type":"response.output_item.added","output_index":0,"item":{"type":"reasoning","id":"rs_1","summary":[]}}),
        json!({"type":"response.reasoning_summary_text.delta","output_index":0,"item_id":"rs_1","delta":"A"}),
        json!({"type":"response.output_item.done","output_index":0,"item":{"type":"reasoning","id":"rs_1","summary":[{"type":"summary_text","text":"A"}],"encrypted_content":"enc"}}),
        json!({"type":"response.completed","response":{"output":[],"usage":{"input_tokens":1,"output_tokens":1}}}),
    ];
    let provider = OpenAiResponsesProvider::with_transport(
        OpenAiResponsesConfig::new("test-key").with_base_url("http://localhost:1/v1"),
        Arc::new(MockTransport {
            body: sse_body(&frames),
            recorded: None,
        }),
    )
    .expect("创建适配器");
    let (_tx, rx) = tokio::sync::watch::channel(false);
    let mut stream = provider
        .stream(
            ChatRequest {
                model: "gpt-4.1".to_owned(),
                messages: Vec::new(),
                tools: Vec::new(),
                structured_output: None,
                prompt_cache: None,
                max_output_tokens: None,
                reasoning_effort: None,
            },
            rx,
        )
        .await
        .expect("事件流");
    let mut kinds = Vec::new();
    while let Some(event) = stream.next().await {
        let event = event.expect("事件");
        kinds.push(match event {
            oc_core::harness::ProviderEvent::ReasoningStarted { index, .. } => {
                format!("start:{index}")
            }
            oc_core::harness::ProviderEvent::ReasoningDelta { index, .. } => {
                format!("delta:{index}")
            }
            oc_core::harness::ProviderEvent::ReasoningCompleted { index, .. } => {
                format!("done:{index}")
            }
            _ => "other".to_owned(),
        });
    }
    assert_eq!(
        kinds,
        vec!["other", "start:0", "delta:0", "done:0", "other", "other"]
    );
}
