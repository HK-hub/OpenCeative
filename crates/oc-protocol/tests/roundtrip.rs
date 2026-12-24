//! 验证协议 DTO 与 JSON-RPC 信封的序列化往返行为。

use oc_protocol::{
    ClientInfo, InitializeParams, InitializeResult, PROTOCOL_VERSION, RequestId, RpcError,
    RpcRequest, RpcResponse, capabilities, methods,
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
