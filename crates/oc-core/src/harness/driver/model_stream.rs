//! Provider 事件流消费：聚合完整响应的同时发布瞬时增量。

use std::collections::BTreeMap;

use futures_util::StreamExt;
use oc_protocol::TransientEvent;

use crate::harness::provider::{
    ChatResponse, ProviderError, ProviderEvent, ProviderStream, ProviderToolCall,
};

use super::loop_runner::LoopState;
use super::transient::TransientEventSink;

/// 消费 Provider 流，返回聚合响应并把文本/reasoning/工具参数增量广播出去。
pub(super) async fn collect_stream_with_events(
    mut stream: ProviderStream,
    state: &mut LoopState<'_>,
    sink: &dyn TransientEventSink,
    mut on_tool_call: impl FnMut(usize, &ProviderToolCall),
) -> Result<ChatResponse, ProviderError> {
    let mut response = ChatResponse::default();
    let mut reasoning = BTreeMap::new();
    while let Some(event) = stream.next().await {
        let event = event?;
        publish_delta(state, sink, &event);
        match event {
            ProviderEvent::TextDelta { delta } => {
                response
                    .content
                    .get_or_insert_with(String::new)
                    .push_str(&delta);
            }
            ProviderEvent::ReasoningCompleted { index, block } => {
                reasoning.insert(index, block);
            }
            ProviderEvent::ToolCallCompleted { index, call } => {
                on_tool_call(index, &call);
                response.tool_calls.push(call);
            }
            ProviderEvent::UsageReported { usage } => response.usage = usage,
            ProviderEvent::ResponseCompleted { finish_reason } => {
                response.finish_reason = finish_reason;
            }
            ProviderEvent::ResponseStarted { .. }
            | ProviderEvent::ReasoningStarted { .. }
            | ProviderEvent::ReasoningDelta { .. }
            | ProviderEvent::ToolCallStarted { .. }
            | ProviderEvent::ToolCallDelta { .. } => {}
        }
    }
    response.reasoning = reasoning.into_values().collect();
    Ok(response)
}

fn publish_delta(state: &mut LoopState<'_>, sink: &dyn TransientEventSink, event: &ProviderEvent) {
    let transient = match event {
        ProviderEvent::TextDelta { delta } => TransientEvent::ModelTextDelta {
            delta: delta.clone(),
        },
        ProviderEvent::ReasoningDelta { index, delta } => TransientEvent::ModelReasoningDelta {
            index: *index,
            delta: delta.clone(),
        },
        ProviderEvent::ToolCallDelta {
            index,
            arguments_delta,
        } => TransientEvent::ToolCallDelta {
            index: *index,
            call_id: state
                .pending_tool_calls
                .get(*index)
                .map(|call| call.id.clone())
                .unwrap_or_default(),
            delta: arguments_delta.clone(),
        },
        _ => return,
    };
    state.transient_seq = state.transient_seq.saturating_add(1);
    sink.publish(super::transient::transient_notification(
        &state.session.id,
        state.meta.run_id,
        state.meta.turn_id,
        state.transient_seq,
        transient,
    ));
}

/// 发布流式复位瞬时事件：提示客户端丢弃当前尝试已累积的增量。
pub(super) fn publish_stream_reset(
    state: &mut LoopState<'_>,
    sink: &dyn TransientEventSink,
    reason: &str,
) {
    state.transient_seq = state.transient_seq.saturating_add(1);
    sink.publish(super::transient::transient_notification(
        &state.session.id,
        state.meta.run_id,
        state.meta.turn_id,
        state.transient_seq,
        TransientEvent::StreamReset {
            reason: reason.to_owned(),
        },
    ));
}
