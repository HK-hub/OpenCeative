//! 流式工具执行：模型流中参数完整的并发安全只读工具提前推测执行。
//!
//! 推测执行不写持久事件；响应通过 `RequestFinish` 后按原票据顺序结算并补发
//! `ToolCallStarted`。重试/阻断/取消时中止并丢弃结果，避免副作用与事件错序。

use std::collections::BTreeMap;
use std::sync::Arc;

use oc_protocol::ToolTicket;
use tokio::sync::{Semaphore, watch};
use tokio::task::JoinHandle;

use crate::harness::clock::{Clock, IdGenerator};
use crate::harness::error::HarnessError;
use crate::harness::provider::ProviderToolCall;
use crate::harness::tool_executor::{
    DefaultToolSchedulingPolicy, ToolExecutionRecord, ToolExecutor, ToolSchedulingPolicy,
    arguments_digest,
};
use crate::harness::tools::StepToolCatalog;

use super::super::loop_runner::LoopState;
use super::super::state_machine::StateMachineAgentLoop;
use super::super::tool_step::ToolRequestFactory;

type SpeculativeHandle = JoinHandle<Result<Option<ToolExecutionRecord>, HarnessError>>;

/// 单次模型尝试内的流式工具执行器；`inner=None` 表示未启用。
pub(super) struct StreamingToolRunner {
    inner: Option<StreamingInner>,
}

struct StreamingInner {
    executor: Arc<dyn ToolExecutor>,
    factory: ToolRequestFactory,
    step_tools: Option<Arc<StepToolCatalog>>,
    scheduling: DefaultToolSchedulingPolicy,
    ids: Arc<dyn IdGenerator>,
    clock: Arc<dyn Clock>,
    cancel: watch::Receiver<bool>,
    permits: Arc<Semaphore>,
    pending: BTreeMap<u32, (ToolTicket, SpeculativeHandle)>,
    started: std::collections::BTreeSet<u32>,
    next_index: u32,
    /// 一旦出现不可推测（写/命令/未知/参数非法）的调用，后续调用不再提前执行，
    /// 保证与工具批次调度中“写工具独占且不得与前后只读工具交错”的语义一致。
    barrier: bool,
}

impl StreamingToolRunner {
    /// 按当前设置与步骤工具快照创建执行器；未启用并行工具时降级为空操作。
    pub(super) fn start(
        agent: &StateMachineAgentLoop,
        state: &LoopState<'_>,
        cancel: watch::Receiver<bool>,
    ) -> Self {
        if !state.settings.parallel_tool_calls || state.step_tools.is_none() {
            return Self { inner: None };
        }
        let scheduling = DefaultToolSchedulingPolicy::new(
            state.settings.parallel_tool_calls,
            state.settings.max_parallel_tool_calls,
        );
        let permits = Arc::new(Semaphore::new(
            state.settings.max_parallel_tool_calls.max(1),
        ));
        Self {
            inner: Some(StreamingInner {
                executor: Arc::clone(&agent.executor),
                factory: agent.tool_request_factory(state),
                step_tools: state.step_tools.clone(),
                scheduling,
                ids: Arc::clone(&agent.ids),
                clock: Arc::clone(&agent.clock),
                cancel,
                permits,
                pending: BTreeMap::new(),
                started: std::collections::BTreeSet::new(),
                next_index: 0,
                barrier: false,
            }),
        }
    }

    /// 模型流完成一个工具调用参数时尝试触发推测执行。
    pub(super) fn on_tool_call(&mut self, index: usize, call: &ProviderToolCall) {
        let _ = index;
        let Some(inner) = &mut self.inner else {
            return;
        };
        // 以到达顺序作为 `call_index`，与 `response.tool_calls` 的下标保持一致；
        // Provider 事件自带的 block index 可能包含文本块而不连续。
        let call_index = inner.next_index;
        inner.next_index = inner.next_index.saturating_add(1);
        let Ok(arguments) = serde_json::from_str::<serde_json::Value>(&call.arguments) else {
            inner.barrier = true;
            return;
        };
        let Some(catalog) = &inner.step_tools else {
            inner.barrier = true;
            return;
        };
        let Some(pinned) = catalog.get(&call.name) else {
            inner.barrier = true;
            return;
        };
        let eligible = !inner.barrier
            && inner
                .scheduling
                .allows_concurrent(pinned.tool().as_ref(), &arguments);
        if !eligible {
            inner.barrier = true;
            return;
        }
        let ticket = ToolTicket {
            id: inner.ids.new_id(),
            run_id: inner.factory.run_id().to_owned(),
            call_index,
            tool_name: call.name.clone(),
            arguments_digest: arguments_digest(&call.arguments),
            issued_at_ms: inner.clock.now_ms(),
        };
        let request = inner.factory.build(&ticket, call);
        let executor = Arc::clone(&inner.executor);
        let cancel = inner.cancel.clone();
        let permits = Arc::clone(&inner.permits);
        let tool_name = call.name.clone();
        // 推测任务只执行只读并发安全工具；调用方在 finish 等待或 discard 中止，
        // 任务本身不写持久事件，因此不会产生孤儿事件或需回滚的副作用。
        let handle = tokio::spawn(async move {
            let Ok(_permit) = permits.acquire_owned().await else {
                return Ok(None);
            };
            let result = executor.execute_speculative(request, cancel).await;
            if let Err(error) = &result {
                tracing::debug!(tool = %tool_name, error = %error, "流式工具推测执行失败");
            }
            result
        });
        if let Some((_, old)) = inner.pending.insert(call_index, (ticket, handle)) {
            old.abort();
        }
        inner.started.insert(call_index);
    }

    /// 中止全部在途推测任务并丢弃结果（响应被拒绝/重试/取消时调用）。
    pub(super) fn discard(&mut self) {
        let Some(inner) = &mut self.inner else {
            return;
        };
        for (_, (_, handle)) in std::mem::take(&mut inner.pending) {
            handle.abort();
        }
    }

    /// 把已启动推测执行的调用标记为 `started_tool_calls`，供取消/失败结算判定为
    /// `outcome_unknown` 而非 `not_started`。
    pub(super) fn mark_started(&self, state: &mut LoopState<'_>, calls: &[ProviderToolCall]) {
        let Some(inner) = &self.inner else {
            return;
        };
        for call_index in &inner.started {
            if let Some(call) = calls.get(*call_index as usize) {
                state.started_tool_calls.insert(call.id.clone());
            }
        }
    }

    /// 等待全部推测任务并按调用序号返回可复用的票据与结果。
    pub(super) async fn finish(
        mut self,
    ) -> (
        BTreeMap<u32, ToolTicket>,
        BTreeMap<u32, ToolExecutionRecord>,
    ) {
        let mut tickets = BTreeMap::new();
        let mut records = BTreeMap::new();
        let Some(mut inner) = self.inner.take() else {
            return (tickets, records);
        };
        for (call_index, (ticket, handle)) in std::mem::take(&mut inner.pending) {
            match handle.await {
                Ok(Ok(Some(record))) => {
                    tickets.insert(call_index, ticket);
                    records.insert(call_index, record);
                }
                Ok(Ok(None)) => {}
                Ok(Err(error)) => {
                    tracing::debug!(call_index, error = %error, "流式工具推测结果被丢弃");
                }
                Err(error) => {
                    tracing::warn!(call_index, error = %error, "流式工具推测任务异常结束");
                }
            }
        }
        (tickets, records)
    }
}
