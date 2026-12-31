# 大模型流式调用与输出能力核查及流式复位调研

- 日期：2026-12-31
- 范围：`ChatProvider::stream` 三协议 SSE、AgentLoop 瞬时事件、IPC `event.delta`、重试/丢弃时的客户端复位语义。
- 关联设计：`docs/design/harness/44-流式输出与尝试复位.md`；关联 ADR：`docs/adr/0053-streaming-output-reset.md`

## 1. 现状核查

1. **模型调用流式**：`ChatProvider::stream` 为唯一调用入口；`openai_chat`（`stream.rs` SSE delta）、`openai_responses`（`stream/decode.rs`/`parser.rs`/`reasoning.rs`）、`anthropic`（`stream.rs` content_block_delta）均把厂商事件归一化为 `ProviderEvent`（TextDelta/ReasoningDelta/ToolCallDelta/ToolCallCompleted/UsageReported/ResponseCompleted）；`retry`/限流/熔断/cassette 包装器均转发 `stream`；`MockProvider` 也按事件序列回放。`tests/provider_protocols.rs` 对三协议流式归一化有断言。
2. **模型输出流式**：`driver/model_stream::collect_stream_with_events` 在聚合完整响应的同时发布 `TransientEvent`（ModelTextDelta/ModelReasoningDelta/ToolCallDelta）；`TransientEventBus` 广播；`ipc.rs::event_pump` 在 `event.subscribe` 后把瞬态事件以 `event.delta` JSON-RPC 通知推送（同一连接处理覆盖命名管道/Unix socket/stdio 测试连接）；`tests/runtime_p2.rs` 验证文本增量。
3. **发现的缺口**：模型尝试可能被 `RequestFinish` retry/Block、响应恢复重试或模型错误重试丢弃，但客户端已收到的增量没有“清空当前尝试”的信号，会把被丢弃尝试与最终尝试的文本拼接；缺少流式复位瞬时事件与测试。

## 2. 参考项目与网络检索（2026-12-31）

| 来源 | 证据 | 结论 |
|---|---|---|
| openclaude | `src/query.ts`、`src/services/tools/StreamingToolExecutor.ts`（流式回退时 `discard()` 丢弃在途工具/部分状态） | 采用“尝试被丢弃时显式复位”的语义；不采用 TS 实现 |
| codex | `codex-rs/core/src/session/turn.rs`（流式事件与重试） | 采用重试边界清空尝试级状态的思路 |
| deepseek-harness | `agent-loop/src/{agent,inbox}.ts`（step/turn 边界） | 确认 step 内尝试与最终消息区分 |
| OpenAI Agents SDK Streaming | `https://openai.github.io/openai-agents-python/streaming/`（HTTP 200） | 响应流式事件模型；无跨尝试复位事件，需客户端按 response/attempt 关联 |
| LangGraph Streaming | `https://docs.langchain.com/oss/python/langgraph/streaming`（HTTP 200） | 值/消息流式输出；无尝试复位语义 |
| PydanticAI Agents | `https://ai.pydantic.dev/agents/`（HTTP 200） | 代理运行流；无跨尝试复位事件 |
| AgentScope Quickstart / Mastra Streaming | 各 HTTP 200 | 消息/UI 流式输出；无尝试复位事件 |

理论/规范映射：**ReAct（arXiv:2210.03629）** 的 Observation 必须对应有效 Action，丢弃的模型尝试不应进入可见历史；**事件流一致性（Server-Sent Events/JSON-RPC 通知语义，W3C SSE 规范 / JSON-RPC 2.0）** 要求客户端可识别状态重置边界，复位事件应携带稳定 `reason` 并单调 `seq`。

## 3. 方案与确认

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | `TransientEvent` 新增 `StreamReset { reason }`；在 `RequestFinish` retry/error、响应恢复重试、模型错误重试时经 `publish_stream_reset` 发布（turn 内 `seq` 递增，随 `event.delta` 下发）；客户端收到后清空当前尝试已累积文本/reasoning/tool 参数；不改变持久事件与最终消息 | **采用** |
| B | 客户端按 step/attempt 关联而非复位事件 | 需要通知携带 attempt 标识且所有旧客户端理解；当前协议更小的改动是显式复位 |
| C | 不处理 | 重试场景文本拼接错误，不可接受 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 4. 影响与验收

- 协议：`oc-protocol` 新增 `TransientEvent::StreamReset`；`cargo xtask schema` 与 schema 漂移检查通过（瞬态事件不在持久 JSON Schema 收集中时不影响生成物）。
- 驱动：`model_stream::publish_stream_reset`；`model_step` 在 `request_finish_retry`、`request_finish_error`、`response_recovery_retry`、`model_error_retry` 四处发布。
- 测试：`tests/streaming_output.rs`（MockProvider + RequestFinish retry：草稿 → StreamReset → 最终；序列化形态 `{"type":"stream_reset","reason":...}`）；`runtime_p2` 流式文本回归；全量门禁。
