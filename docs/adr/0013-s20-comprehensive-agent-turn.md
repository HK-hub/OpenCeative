# ADR-0013：s20 综合 Agent Turn（四阶段 Hook、Turn Packet 与 Stop 有界续跑）

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队 + 用户方向确认（方案 A；选项工具在 Default 模式不可用，已按规范记录并采用推荐项）
- 取代：无（扩展 s04 Hooks 与 AgentLoop 装配，不改变对外协议）

## 背景

s01–s19 各机制已分别落地，但 s20 要求把它们放回同一个 `StateMachineAgentLoop` 并验证协同。现状缺口：Hook 只有 `PreToolUse`/`PostToolUse`，缺少 `UserPromptSubmit`/`Stop`；`Harness` 执行器与 `StateMachineAgentLoop::new`、后台/Cron/子代理/团队注入 turn 各自创建 `HookRegistry`，Harness 上注册的 Hook 无法作用到注入 turn；系统提示词只在 turn 开始渲染一次；没有 Stop 反馈续跑；缺少综合 E2E。调研见 `docs/research/20261229-s20-comprehensive-agent-turn.md`：Claude Code/Codex/OpenClaude/Qwen Code/Grok Build 均支持 `UserPromptSubmit`（阻断/附加上下文）与 Stop 阻断续跑，Qwen Code 定义 `DEFAULT_STOP_HOOK_BLOCK_CAP=8`、`MAX=100`；Pi 用 follow-up 在模型将停时继续外层循环；AgentScope/Rig/PydanticAI/Mastra 均强调每模型步重新装配上下文/工具池。理论依据为 ReAct 观察回灌、SWE-agent ACI、Reflexion/Self-Refine 反馈迭代与 AI Agents That Matter 的停止/成本约束。本项目复用现有 Tokio `RwLock`、SeaORM 配置中心、消息/事件仓储与 `AgentRun` 纯状态机，不新增依赖。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 四阶段 Hook（含 UserPromptSubmit/Stop）+ 共享注册表 + 每模型步 Turn Packet + Stop 反馈续跑与上限配置 + 综合 E2E | 驱动层/装配层改动多、全部 `StateMachineAgentLoop::new` 调用方更新、Stop 增加模型调用次数 | **采用** |
| B | A + 模型可调用 `compact` 工具 + max_tokens continuation + PreCompact/PostCompact Hook + MCP 状态段 | 需新增 SessionCompactor 与预算贯通、跨厂商 max_tokens 契约差异大 | 不采用（留后续独立调研） |
| C | 仅共享 Hook 注册表与综合 E2E，不新增 UserPromptSubmit/Stop 与配置 | s20 四类 Hook 仍缺两类，验证闭环无法实现 | 不采用 |

## 决策

### 1. 四阶段 Hook 与共享注册表

1. `HookEvent` 扩展为 `UserPromptSubmit`、`PreToolUse`、`PostToolUse`、`Stop`；新增 `StopOutcome{Completed,Cancelled,Failed}`。
2. `HookContext` 改为不可变值对象：`HookScope{session_id,run_id,turn_id,cwd}` + 类型化 `HookPayload::{Tool{tool_name,arguments,output}, UserPrompt{prompt}, Stop{outcome,last_assistant_message,stop_hook_active}}`，通过构造函数与访问器读写。
3. `HookDecision` 扩展为 `Continue | Block{reason} | Inject{context}`；`HookRegistry::evaluate` 首个 `Block` 短路并加 `[hook名]` 前缀，其余 `Inject` 按注册顺序合并并带 `[hook名]` 前缀；工具 Hook 忽略 `Inject` 上下文。
4. `HookRegistry` 内部改为 `Arc<RwLock<Vec<Arc<dyn Hook>>>>`：克隆共享列表，`register(&self)` 支持运行期注册；求值前克隆列表，不持锁调用用户代码。
5. `Harness` 新增 `pub hooks: Arc<HookRegistry>`，由 `Harness::new` 创建唯一实例并注入 `ToolExecutor`、`StateMachineAgentLoop`（`from_harness`）、后台/Cron/子代理/团队运行时与 `AgentBuildContext`；`StateMachineAgentLoop::new` 改为接收 `AgentLoopDeps{repositories,provider,tools,policy,approvals,settings,hooks}`，所有调用方（含测试）同步替换。
6. `AuditHook` 记录 `hook.prompt.submit`/`hook.tool.pre`/`hook.tool.post`/`hook.stop`（Stop 带 outcome 属性）。

### 2. UserPromptSubmit

1. `StateMachineAgentLoop::start_turn` 在持久化用户消息和写入 `TurnStarted` 之前求值 `UserPromptSubmit` Hook。
2. `Block{reason}`：返回 `HarnessError::HookBlocked{event,reason}`（失败码 `hook_blocked`），不写消息/事件/快照、不调用模型、不触发 Stop Hook；`run_turn_internal` 记录 `turn.blocked` 遥测并结束 turn span。
3. `Inject{context}`：作为本轮 Hook 上下文保存到 `LoopState.hook_context`，每个模型步追加到系统提示词（`# Harness Hook Context` 段落）；不写入用户消息，不污染 transcript。
4. `run_injected_turn`（后台/Cron/子代理/团队通知）不触发 UserPromptSubmit。

### 3. 每模型步 Turn Packet 与工具配对投影

1. 新增内部 `ModelTurnPacket{projection,tools,system_prompt}`；`prepare_model_context` 每个模型步重新渲染系统提示词（基础模板 + 身份 + 工作区 + Hook 上下文）、重新加载消息/压缩记录/记忆/技能/动态工具定义，并将同一快照用于 token 估算、精确计数、压缩策略与最终 `ChatRequest`；溢出恢复返回同类型新 packet。
2. `ConversationFragment` 投影时保证 assistant `tool_calls` 与对应 `Tool` 结果相邻：工具执行期间追加到 transcript 的后台/定时/团队注入消息（append-only 顺序保留）在模型投影中延后到全部对应工具结果之后，满足 Anthropic/OpenAI 工具消息顺序契约。
3. 动态工具（MCP 刷新/运行期注册）在下一模型步通过 `tools.definitions()` 进入工具池，无需重启 turn。

### 4. Stop 有界反馈续跑

1. 模型无工具调用进入 `Done` 时求值 `Stop` Hook（payload 含 `Completed`、最后助手答复、`stop_hook_active`）。
2. `Continue` 正常完成；`Block{reason}` 或 `Inject{context}` 视为反馈，若非空且未达上限：写入 `MessageRole::User` 的 harness 注入消息（含 `[harness]` 声明、`<stop-hook-feedback attempt="N">` 标签、按 `max_tool_output_chars` 截断），调用 `AgentRun::continue_after_stop_hook()` 纯迁移回 `Ready`，保存快照并继续循环；后续 Stop Hook 收到 `stop_hook_active=true`。
3. 新增配置 `harness.stop_hook_block_cap`（integer，默认 8，1..=100，进入 `HarnessSettings`、单一 baseline 种子与 `RuntimeConfig`，配置总数 111→112）；达到上限后忽略 Block/Inject，记录 `hook.stop.block_cap_exceeded` 与 warn 日志，按当前答复完成；空反馈不续跑。
4. `AgentRun::continue_after_stop_hook()` 保留 `model_calls`，续跑继续受模型步数预算限制；`Stop` 续跑次数由上述配置独立限制，防止无限循环。
5. `finish_cancelled`/`finish_failed` 以 `Cancelled`/`Failed` 观察 Stop Hook（不续跑）；`HookBlocked` 不触发 Stop Hook。

### 5. 边界与配置

- 本批不新增模型可调用 `compact` 工具（保留 `session.compact` RPC、请求前自动压缩与溢出恢复压缩），不实现命令/shell Hook、PreCompact/PostCompact、SessionStart/End、MCP 状态段、max_tokens continuation、steering/follow-up 队列。
- 内置工具保持 47；对外协议 DTO/schema 不变，`PROTOCOL_VERSION` 保持 `2026-12-28.1`；不新增 crate。
- 综合 E2E 使用本地 OpenAI Responses 模型配置（默认 `http://127.0.0.1:3425/v1`、`group/free-and-prod`、本地测试 key，支持 `OPEN_CREATIVE_TEST_MODEL_BASE_URL`/`OPEN_CREATIVE_TEST_MODEL_API_KEY`/`OPEN_CREATIVE_TEST_MODEL` 覆盖），遵循真实厂商契约测试惯例标记 `#[ignore]`，显式 `--ignored` 运行；确定性 Hook 边界测试继续使用脚本化 Provider。

## 测试与验收

- 白盒 `src/testing/hooks.rs`：四事件审计、Block 短路、Inject 合并、克隆共享注册、上下文访问器、cap 范围校验。
- 状态机 `crates/oc-agent/tests/agent_run.rs`：`continue_after_stop_hook` 重开 Completed 且保留模型预算；非法阶段拒绝；续跑耗尽预算失败。
- 生命周期 `tests/s20_hooks_lifecycle.rs`：UserPromptSubmit 阻断（无消息/无 turn 事件、`hook_blocked`）/每步注入；Stop 反馈续跑与 `stop_hook_active`；cap 限制；失败 turn 仅观察；Harness 共享 Hook 在后台注入 turn 生效。
- 上下文投影 `tests/context.rs`：通知插在 tool_call 与 tool_result 之间时投影重排为 tool_result 相邻、通知延后。
- 综合 E2E `tests/s20_comprehensive_turn.rs`（`#[ignore]`，真实本地模型）：UserPromptSubmit 注入 + 记忆/技能 + Pre/Post Hook + 真实工具调用 `s20_bridge` + 通知注入 + 动态 `mcp__docs__search` 下一轮可见 + Stop 反馈续跑 + 消息/事件/快照持久化。
- 配置 `tests/runtime_config.rs`：`harness.stop_hook_block_cap` 默认 8、覆盖 3；`testing/hooks.rs` 校验 0/101 拒绝。

## 后果与风险

- 收益：四类 Hook 生命周期与共享注册表补齐，普通/注入 turn 行为一致；每模型步装配的 Turn Packet 与工具配对投影消除上下文陈旧与厂商消息顺序破坏；Stop 反馈续跑支持验证-修复闭环且有独立上限。
- 风险/约束：Stop 续跑会额外消耗模型调用与墙钟预算，受 cap 与 `AgentRun` 预算双重约束；Hook 反馈消息以 `MessageRole::User` 持久化但带 harness 注入声明与标签，客户端需识别前缀；Hook 仍是进程内同步可信代码，命令型 Hook 需后续引入执行环境与沙箱，不得直接执行外部脚本。
- 兼容：开发期无内部兼容别名；外部协议/配置中心保持语义稳定。
