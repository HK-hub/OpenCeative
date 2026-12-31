# ADR-0050：流式工具执行（Streaming Tool Execution）

- 状态：已接受（2026-12-31）
- 关联调研：`docs/research/20261231-streaming-tool-execution.md`
- 关联设计：`docs/design/harness/41-流式工具执行.md`

## 背景

模型流已支持文本/reasoning/工具参数增量，但工具批次必须等待完整响应结束才执行；OpenClaude `StreamingToolExecutor` 与 Claude Code 在工具参数完成时并行执行并发安全工具。本项目需要在不破坏事件顺序、审批语义与 RequestFinish 重试/阻断的前提下获得该能力。

## 决策

1. `ToolExecutor` 新增 `execute_speculative`：仅当 `prepare_call` 策略为 `Allow` 时执行，不写 `ToolCallStarted`、不触发审批；否则返回 `Ok(None)`。
2. `StreamingToolRunner` 在模型流 `ToolCallCompleted` 时对 `concurrency_safe(args)` 工具创建预构建 `ToolTicket` 并并发推测执行（受 `parallel_tool_calls` 与 `max_parallel_tool_calls` 约束）。
3. 响应经 `RequestFinish` 通过后 `finish()` 等待结果并写入 `LoopState` 预取映射；`finish_tool_response` 复用票据，`tool_step` 按 ticket 顺序补发 `ToolCallStarted` 并落库；retry/block/cancel/错误调用 `discard()` 中止并丢弃。
4. 写/命令/需审批/非并发安全工具不进入推测路径；不新增协议/表/配置/依赖。

## 备选方案

- 全工具流中执行：提前产生副作用与审批，无法回滚 RequestFinish 重试/阻断；不采用。
- 不实现：与参考 Agent 延迟差距保留；不采用。

## 后果

- 正面：只读工具在模型流期间提前完成，降低多工具响应延迟；保持事件顺序、票据复用、审批与重试语义；`parallel_tool_calls=false` 可完全关闭。
- 风险：推测任务需被可靠 abort/await，避免孤儿任务；PreToolUse/PostToolUse Hook 在流期间运行；仅允许 Allow 只读工具降低误用面。
