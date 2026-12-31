# ADR-0053：大模型流式输出与尝试复位（StreamReset）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-streaming-output-reset.md`
- 关联设计：`docs/design/harness/44-流式输出与尝试复位.md`

## 背景

核查确认项目已具备完整流式能力：三协议 `ChatProvider::stream` SSE 归一化、`collect_stream_with_events` 发布瞬时增量、IPC `event.delta` 推送。缺口在于模型尝试被 RequestFinish retry/Block、响应恢复重试或模型错误重试丢弃时，客户端缺少清空已累积增量的信号，导致被丢弃尝试与最终尝试文本拼接。

## 决策

1. `TransientEvent` 新增 `StreamReset { reason: String }`（serde 标签 `stream_reset`），随现有瞬时事件总线与 `event.delta` 下发，不落库。
2. `driver/model_stream::publish_stream_reset` 使用 turn 内 `transient_seq` 发布；在 `request_finish_retry`、`request_finish_error`、`response_recovery_retry`、`model_error_retry` 四个丢弃点触发。
3. 客户端收到 `stream_reset` 清空当前 assistant 流式缓冲；最终答复以持久化消息/turn 结果为准。不新增依赖/表，`PROTOCOL_VERSION` 保持 `0.1.0`。

## 备选方案

- 不处理：重试后输出文本拼接错误，不采用。
- 为增量增加 attempt 标识：需要客户端跨尝试管理缓冲且协议改动更大；显式复位更简单可靠。

## 后果

- 正面：流式输出在重试/丢弃后保持客户端显示一致；复用现有瞬时总线与通知通道；不改变持久事件/最终消息。
- 风险：新增瞬时事件需客户端实现处理（未处理时忽略未知事件仍可工作，但重试显示可能拼接）；`StreamReset` 不参与持久游标，断线重连仍依赖持久事件快照。
