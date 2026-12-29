//! 验证协议 DTO 与 JSON-RPC 信封的序列化往返行为。

use oc_protocol::{
    ClientInfo, InitializeParams, InitializeResult, MessageNode, MessageReasoningBlock,
    MessageReasoningKind, MessageRole, ModelCostSummaryDto, PROTOCOL_VERSION, RequestId, RpcError,
    RpcRequest, RpcResponse, RuntimeCostParams, RuntimeCostResult, capabilities, methods,
};

#[test]
fn initialize_request_round_trips_as_json_rpc() {
    let request = RpcRequest::from_params(
        RequestId::Integer(1),
        methods::INITIALIZE,
        &InitializeParams {
            protocol_version: PROTOCOL_VERSION.to_owned(),
            client: ClientInfo {
                name: "opencreative-test".to_owned(),
                version: "0.1.0".to_owned(),
            },
            capabilities: vec![capabilities::EVENTS_CURSOR.to_owned()],
            auth_token: "test-token".to_owned(),
        },
    )
    .expect("params must serialize");

    let encoded = serde_json::to_string(&request).expect("request must serialize");
    let decoded: RpcRequest = serde_json::from_str(&encoded).expect("request must deserialize");

    assert_eq!(decoded, request);
    assert_eq!(decoded.jsonrpc, "2.0");
    assert_eq!(decoded.method, "initialize");
}

#[test]
fn reasoning_message_and_cost_dtos_round_trip() {
    let message = MessageNode {
        id: "m1".to_owned(),
        session_id: "s1".to_owned(),
        parent_id: None,
        role: MessageRole::Assistant,
        content: "完成".to_owned(),
        attachments: Vec::new(),
        reasoning: vec![MessageReasoningBlock {
            kind: MessageReasoningKind::Text,
            text: "思考".to_owned(),
            signature: Some("sig".to_owned()),
            encrypted_content: Some("enc".to_owned()),
            provider_item_id: Some("rs_1".to_owned()),
        }],
        tool_calls: Vec::new(),
        tool_call_id: None,
        created_at_ms: 1,
    };
    let encoded = serde_json::to_string(&message).expect("消息序列化");
    let decoded: MessageNode = serde_json::from_str(&encoded).expect("消息反序列化");
    assert_eq!(decoded, message);

    let params = RuntimeCostParams {
        session_id: Some("s1".to_owned()),
        ..RuntimeCostParams::default()
    };
    let params_json = serde_json::to_value(&params).expect("参数序列化");
    assert_eq!(params_json["session_id"], "s1");
    assert!(params_json.get("project_id").is_none());

    let result = RuntimeCostResult {
        requests: 1,
        input_tokens: 2,
        output_tokens: 3,
        cache_read_tokens: 1,
        cache_write_tokens: 1,
        total_cost_micros: 4,
        catalog_priced_requests: 1,
        unknown_pricing_requests: 0,
        by_model: vec![ModelCostSummaryDto {
            model: "gpt-4o-mini".to_owned(),
            requests: 1,
            input_tokens: 2,
            output_tokens: 3,
            cache_read_tokens: 1,
            cache_write_tokens: 1,
            total_cost_micros: 4,
        }],
    };
    let result_json = serde_json::to_string(&result).expect("结果序列化");
    let decoded: RuntimeCostResult = serde_json::from_str(&result_json).expect("结果反序列化");
    assert_eq!(decoded, result);
}

#[test]
fn success_and_error_responses_use_json_rpc_envelopes() {
    let result = InitializeResult {
        protocol_version: PROTOCOL_VERSION.to_owned(),
        server_version: "0.1.0".to_owned(),
        capabilities: vec![capabilities::EVENTS_CURSOR.to_owned()],
        server_time_ms: 1_700_000_000_000,
    };
    let success = RpcResponse::success(RequestId::String("req-1".to_owned()), &result)
        .expect("result must serialize");
    let encoded_success = serde_json::to_value(&success).expect("response must serialize");
    assert_eq!(encoded_success["jsonrpc"], "2.0");
    assert_eq!(encoded_success["result"]["server_version"], "0.1.0");
    assert!(encoded_success.get("error").is_none());

    let error = RpcResponse::error(RequestId::Null, RpcError::new(-32700, "parse error"));
    let encoded_error = serde_json::to_value(&error).expect("response must serialize");
    assert!(encoded_error.get("result").is_none());
    assert_eq!(encoded_error["error"]["code"], -32700);
    assert_eq!(encoded_error["id"], serde_json::Value::Null);
}

#[test]
fn protocol_version_is_pinned_to_0_1_0_during_0_x_development() {
    // 0.x 开发期尚未进行任何生产发布：协议版本固定为 0.1.0，不随破坏性
    // 变更递增；首次正式发布并冻结协议后再启用版本演进规则。
    assert_eq!(PROTOCOL_VERSION, "0.1.0");
}
