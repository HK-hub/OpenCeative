# 流式工具执行（Streaming Tool Execution）调研与选型

- 日期：2026-12-31
- 范围：`oc-core` 模型步流式消费、工具执行器推测执行、事件/票据复用与重试丢弃。
- 关联设计：`docs/design/harness/41-流式工具执行.md`；关联 ADR：`docs/adr/0050-streaming-tool-execution.md`

## 1. 问题与目标

当前 AgentLoop 在模型流结束后才进入工具批次：模型逐 token 生成文本与工具参数，若一次响应包含多个只读工具（grep/read/glob），必须等待整个响应（包括后续工具参数文本）完成才开始执行，首字节到首工具结果延迟高。OpenClaude 的 `StreamingToolExecutor` 在工具参数流完成时立即按并发安全策略执行，并按接收顺序回放结果；流回退/中止时 `discard()` 丢弃全部在途结果。目标：在不破坏 Event/AgentRun/审批/RequestFinish 不变量的前提下，让**并发安全且策略为 Allow 的只读工具**在模型流中推测执行，响应结算后按票据顺序写回数据库；重试/阻断/取消时中止并丢弃。

非目标：不实现流式持久化 assistant 中间态；不推测执行需要审批、写操作、命令或策略非 Allow 的工具；不改变工具批次顺序语义与 `ToolCallStarted/ToolCallCompleted` 事件契约；不新增协议/配置/表。

## 2. 本地参考项目全量扫描（references/，2026-12-31）

| 项目 | 提交/证据 | 结论 |
|---|---|---|
| openclaude | `02223d9`；`src/query.ts`（streaming/tools/post-tools 阶段）、`src/services/tools/StreamingToolExecutor.ts`（并发安全工具并行、独占工具串行、结果按接收顺序、`discard()` 中止在途任务） | **采用**：流中完成即执行、并发安全分类、接收顺序缓存、discard 中止；不采用 TS async generator 与进度消息机制 |
| codex | `c38deaa`；`codex-rs/core/src/tools/parallel.rs`、`session/turn.rs`（并行工具与 turn 取消） | **采用**：只读并发上限与取消传播；不采用其整包任务系统 |
| deepseek-harness | `agent-loop/src/{agent,inbox}.ts`（step 边界与工具结果合成） | 确认 turn/step 不变量与失败工具合成结果；未发现流式工具执行实现，排除 |
| claude-code | `ff48a07`；提示词/变更日志（并行工具调用、hooks） | 采用“读写工具不得并行”的语义约束；无源码，仅作语义依据 |
| grok-build | `2bdd1d6`；`xai-tool-types`、workflow host | 工具类型化与并发约束；无流式执行器，排除 |
| rig | `96958b7`；`rig-agent/src/agent/{engine,runner}.rs` | sans-IO 运行器与工具目录；无流式中途执行，排除 |
| qwen-code | `b41dd701`；`packages/core/src/tools/*` | 工具白名单与审批；无流式执行器，排除 |
| opencode | `b12e47f1`；`packages/core/src/session/runner/{llm,step}.ts` | 模型流归一化与 Step Outcome；工具批次在响应后执行，排除 |
| gemini-cli / crush / cline / aider / goose / minimax-code / openhands / pi / system-prompts-leaks | 各自目录与 `rg streaming/tool` 检查 | 未发现可复用的流式工具执行架构；排除（system-prompts-leaks 仅提示词语义参考） |

## 3. 网络检索记录（2026-12-31）

`web_search` 工具不可用（schema 错误），改用 curl 直接抓取：

| 来源 | URL | 状态 | 用途 |
|---|---|---|---|
| OpenAI Agents SDK Streaming | `https://openai.github.io/openai-agents-python/streaming/` | HTTP 200 | 事件流式输出模型响应；无工具流中提前执行 |
| LangGraph Streaming | `https://docs.langchain.com/oss/python/langgraph/streaming` | HTTP 200 | 节点/值/消息流式输出；工具并发在节点内执行 |
| PydanticAI Agents | `https://ai.pydantic.dev/agents/` | HTTP 200 | Agent 运行与工具调用；无流式工具执行器 |
| AgentScope Quickstart | `https://docs.agentscope.io/latest/en/quickstart/` | HTTP 200 | 消息流与工具调用；无流式工具执行器 |
| Mastra Streaming Overview | `https://mastra.ai/docs/streaming/overview` | HTTP 200 | 流式输出，无工具流中提前执行 |

结论：外部框架提供响应流式输出，但“工具参数完成即执行”仅见 OpenClaude/Claude Code 类 Agent；本次按 OpenClaude 语义实现并收敛到只读+Allow+无审批边界。

## 4. 理论/标准映射

1. **ReAct（arXiv:2210.03629）**：Thought-Action-Observation 交错，工具执行越早越缩短反馈回路；映射到流中参数完成即推测执行。
2. **乐观并发控制（Kung & Robinson 1981, ACM TODS, DOI 10.1145/319566.319567）**：先执行后验证，冲突时丢弃/重试；映射到响应结算前推测执行、RequestFinish retry/block 时 `discard()`，仅对无副作用只读工具生效。

## 5. 方案与确认

| 方案 | 描述 | 结论 |
|---|---|---|
| A（推荐） | 流中 `ToolCallCompleted` 触发：仅当 `parallel_tool_calls=true`、工具 `concurrency_safe(args)` 为真且执行器 `prepare_call` 策略为 `Allow`（不触发审批）时，经 `ToolExecutor::execute_speculative` 执行；不写持久事件；响应结算通过 RequestFinish 后等待结果、复用预构建票据与结果，在正常工具步按 ticket 顺序补发 `ToolCallStarted` 并落库；retry/block/cancel 中止并丢弃 | **采用** |
| B | 全工具流中执行（含审批/写工具） | 会提前产生副作用与审批事件，RequestFinish 重试/阻断无法回滚，且事件顺序错乱；不采用 |
| C | 不实现 | 与 OpenClaude/Claude Code 差距保留；不采用 |

- Default 模式无选项式 ask-user-question 工具；按规则记录后采用推荐方案 A。

## 6. 自我否定批评

1. **“流中执行会不会提前写事件？”** `execute_speculative` 复用 `prepare_call`（Schema/策略/PreToolUse Hook）+ 执行，但不写 `ToolCallStarted`、不做审批；`ToolCallStarted` 在正常工具步按票据顺序补发，保证 `AssistantMessage` 落库后才出现工具事件。
2. **“会不会重复执行？”** 预构建 `ToolTicket` 与 `ToolExecutionRecord` 存入 `LoopState`；`finish_tool_response` 复用票据，`apply.rs` 命中缓存后直接落库不再次执行（测试断言执行次数为 1）。
3. **“RequestFinish retry/block 怎么办？”** 推测任务只读；retry/block/取消时 `discard()` 中止任务并丢弃结果，不写任何消息/事件；重试后的新响应重新建立推测执行。
4. **“审批与安全边界？”** 只有 `PolicyAction::Allow` 才能推测执行；需要 Ask/Deny 或非并发安全工具走原路径，不改变审批语义。
5. **“是否重复造轮子？”** 复用既有 `ToolExecutor`/`DefaultToolSchedulingPolicy`/`ToolRequestFactory`/事件与票据体系，不新增依赖/协议/表/配置（复用 `parallel_tool_calls` 开关）。

## 7. 影响与验收

- 代码：`tool_executor/{ports,execute,executor}.rs`、`driver/tool_step/{request,apply,mod}.rs`、`driver/model_step/{mod,stream_tools,finish}.rs`、`driver/{model_stream,loop_runner,pipeline/turn_run}.rs`。
- 测试：`tests/streaming_tool_execution.rs`（流中执行并只落库一次、重试丢弃并重执行、写工具/关闭并行不提前执行）；P2/step/hook/工具回归。
