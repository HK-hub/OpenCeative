//! Harness 测试共享 Provider 响应构造。

use oc_core::harness::{ChatResponse, ProviderToolCall};

/// 构造一次工具调用响应。
pub fn tool_response(call_id: &str, tool_name: &str, arguments: &str) -> ChatResponse {
    ChatResponse {
        content: None,
        reasoning: Vec::new(),
        tool_calls: vec![ProviderToolCall {
            id: call_id.to_owned(),
            name: tool_name.to_owned(),
            arguments: arguments.to_owned(),
        }],
        usage: Default::default(),
        structured_output: None,
    }
}

/// 构造一次最终文本响应。
pub fn final_response(content: &str) -> ChatResponse {
    ChatResponse {
        content: Some(content.to_owned()),
        reasoning: Vec::new(),
        tool_calls: Vec::new(),
        usage: Default::default(),
        structured_output: None,
    }
}
