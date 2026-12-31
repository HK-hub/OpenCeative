# 调研与决策：AgentLoop Hook 瀑布与步骤/请求生命周期扩展点

- 日期：2026-12-31
- 关联设计：`docs/design/harness/39-AgentLoop Hook瀑布与步骤扩展点.md`
- 关联 ADR：`docs/adr/0048-agentloop-hook-waterfall.md`
- 关联规则：`AGENTS.md` 第 2、3、5、6、9、10、16 节；项目 Skill `technical-selection-research`
- 调研结论：当前 Hook 总线已有 37 个事件，但缺少成熟 Agent 在模型步与请求结算处的两个关键瀑布扩展点：DeepSeek Harness 的 `agent/pre-step`（步骤前接纳/拒绝/改写与注入）和 `agent/request-finish`（每次模型尝试结束后的重试/接纳决策）；同时持久 `StepStarted/StepEnded` 事件未暴露为 Hook 观察事件。`agent/turn-stopping` 与现有 `Stop` Hook 的反馈续跑语义重合，本轮不重复造同义事件，而是把 `Stop` 明确映射为 turn-stopping 等价点。采用方案 A：新增 `PreStep`/`RequestFinish`/`StepStarted`/`StepEnded` 四个 Hook 事件（37→41），为 `HookOutcome` 增加有界 `retry` 决策与 `RequestFinish` 的 `updatedOutput` 改写，新增 `hooks.request_finish_max_retries` 配置与命令 Hook JSON `decision:"retry"`，并全部接入真实 AgentLoop。

## 1. 问题与约束

### 1.1 当前差距

1. **步骤前无扩展点**：`TurnStart` 只在 turn 启动时触发；进入每个逻辑 Step 后直接 `prepare_model_context` / `emit_model_resolved` / 模型请求。监听器无法在单步开始前阻断某一步，或为即将装配的提示词注入上下文。
2. **模型尝试结束无统一决策点**：`PostModelRequest` 仅观察成功响应，`ModelRequestFailed` 仅观察失败；现有 `FailureClassifier`/`RecoveryPolicy` 决定重试，但用户/插件无法在一次模型响应完成后要求“重试该 Step”“阻断或改写模型输出”，无法实现 DeepSeek `agent/request-finish` 式策略。
3. **步骤生命周期不可 Hook 观察**：已有持久 `StepStarted/StepEnded` 事件，但监听器/命令 Hook 无法订阅步骤开始与结束，审计与 UI/插件扩展只能被动读事件。
4. **HookOutcome 缺少 retry 语义**：`HookVerdict` 只有 Continue/Allow/Block；命令 Hook JSON 只能 `block/allow`，无法表达“请求重试”。
5. **重试必须有界**：若允许 RequestFinish Hook 无限要求重试，会在同一 Step 内形成死循环；需要配置化的重试上限并 fail closed。
6. **turn-stopping 已有等价能力**：现有 `Stop` Hook 可在模型自然完成、turn 收尾前阻断并注入反馈续跑；新增 `TurnStopping` 只会形成双同义事件，不应为了对齐命名而制造冗余。

### 1.2 约束

- 不修改消息表/事件表/协议 Schema：`oc-protocol` 仍只含既有持久事件；本批是 `oc-core` Hook 总线扩展，`PROTOCOL_VERSION` 保持 `0.1.0`。
- 不重写为事件溯源 Session Log；DeepSeek `pre-step` 对已领取输入的“改写/拒绝”依赖未落盘 claim 语义，本项目输入消息已 append-only，因此 PreStep 只支持阻断与上下注入，不篡改已持久化消息。
- 保持现有 `PostModelRequest`、`PreModelRequest`、`ModelResolved`、`Stop` 等事件与测试语义；新增 Hook 不能改变默认无监听器时的执行结果。
- 配置必须进入配置中心（`hooks.request_finish_max_retries`，默认 1，范围 0..=5），非法值启动/热重载拒绝。
- 新增公开 API/复杂并发/重试/安全路径必须有中文注释与失败路径测试。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号与 `references/` 一致。

| 项目 | 提交号 | Hook 相关性 | 证据路径 | 生命周期/Hook 组织方式 | 可借鉴与不采用项 |
|---|---|---|---|---|---|
| deepseek-harness | `e018ed8b99` | 最高（主参考） | `docs/{architecture,agent-lifecycle}.zh.md`、`packages/core/agent-loop/README.zh.md`、`packages/core/agent-loop/src/agent.ts` | `agent/pre-step` 在步骤打开前接纳/拒绝/改写已领取输入；`agent/request-finish` 在每次模型尝试结算时决定 `keep/retry`；`agent/turn-stopping` 为 serial 终止检查；`request-finish` 可决定失败尝试重试或成为 assistant message | **采用**：PreStep 阻断/注入、RequestFinish 重试/改写/阻断、有界重试、步骤与 Stop 分层；**不采用（本轮）**：对未落盘输入 claim 的改写（需事件溯源 Session Log）、全量 Cordis waterfall 插件框架 |
| opencode | `b12e47f12d` | 高 | `packages/core/src/session/runner/{index,llm,step}.ts`、`packages/core/src/session/context.ts` | Step attempt 显式区分 Completed/Retry/Compacted/EmptyResponse 等 Outcome；上下文 select/load 在步骤前固定；无独立用户 Hook waterfall | **采用**：Step Outcome/Retry 显式化、步骤边界稳定上下文；**不采用**：Effect 运行时与 transport 重放缓存 |
| codex | `c38deaad74` | 高 | `codex-rs/protocol/src/hooks.rs`、`codex-rs/core/src/session/{turn,turn_context,step_context}.rs`、`hook_runtime` | Hook 覆盖 turn/step/tool；`run_turn` 在采样前后与 completion 处执行钩子；`StepContext` 在每步固定 | **采用**：步骤前快照、turn completion checkpoint、Hook 只观察/有界阻断；**不采用**：rollout 重建与异步 compaction |
| openclaude | `02223d95c6` | 高 | `src/utils/hooks/AsyncHookRegistry.ts`、`src/query.ts`、`src/query/stopHooks.ts`、`src/query/toolFailureLoopGuard.ts` | `AsyncHookRegistry` 支持同步/异步 Hook、超时、CRUD；`query.ts` 单循环整合 Stop Hook、工具失败循环守卫与 token budget | **采用**：同步/异步 listener、Stop 反馈续跑与有界守卫；**不采用**：全局 React/Node Hook 状态与完整 shell 解析栈 |
| rig | `96958b725c` | 高（Rust） | `crates/rig-agent/src/agent/{engine,runner,hook,completion}.rs` | `HookStack` 在 run/model/tool 边界组合；sans-IO 状态机由 driver 触发 Hook，completion 结算 | **采用**：Hook 端口/组合根注入、状态机与 Hook 分离；**不采用**：用 rig 替换现有 `StateMachineAgentLoop` |
| pi | `a6f957f279` | 中 | `packages/agent/src/agent-loop.ts`、`packages/coding-agent/src/core/agent-session.ts` | 双层 loop 在 step/turn 边界提供 before/after tool 与 continuation hook | **采用**：步骤/工具/续跑三段边界；**不采用**：其扩展 API 形状 |
| minimax-code | `83d6ef829e` | 中 | `packages/agent-core/src/pi-turn-runner/{turn,llm-retry,llm-preemption}.ts` | Turn runner 在 LLM 调用前后组合 hook/retry/preemption；step end hooks 可观察 | **采用**：请求前/后与 step end 观察、重试守卫；**不采用**：其宿主框架与业务事件桥 |
| qwen-code | `b41dd7011d` | 中 | `packages/core/src/core/agent-loop.ts` | 统一 query loop；Hook 以工具/会话生命周期为主 | **不采用**：TS 运行时；仅作 loop 边界对照 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/core/coreToolHookTriggers.ts`、`client.ts` | 工具 Hook 触发与 client 查询循环；无步骤前/请求结算 waterfall | **不采用**：Node 客户端循环；只参考工具 Hook 触发 |
| cline | `9989d14323` | 中 | `sdk/packages/core/src/ClineCore.ts`、`docs/customization/hooks.mdx` | Task Hook 生命周期覆盖任务创建/完成；无统一 Step 生命周期 Hook | **不采用**：SDK/Node 体系；参考任务声明式 Hook |
| crush | `815e0190c7` | 中 | `internal/hooks/*`、`internal/agent/*` | Hook 聚合与工具/会话边界；Go 运行时 | **不采用**：Go 实现；参考聚合器顺序与错误隔离 |
| grok-build | `2bdd1d6a63` | 低 | `crates/codegen/xai-grok-shell/src/session/*`（已检查） | 会话 loop/goal/compaction，无独立 pre-step request-finish 扩展点 | 已检查排除 |
| openhands | `d013c64a6b` | 低 | 仓库根事件/运行时模块（已检查） | 事件流驱动运行时；非本地 Hook waterfall | 已检查排除 |
| aider | `5dc9490bb3` | 低 | `aider/coders/*`、`aider/run_cmd.py` | 单 REPL loop，无 Hook 总线 | 已检查排除 |
| goose | `bdaead1654` | 低（已降权） | `crates/goose/src/*` | 单会话执行器/extension；非本轮重点 | 已检查排除 |
| system-prompts-leaks | `b805324127` | 非实现 | 提示词语料 | 无运行时实现 | 已检查排除 |

> `references/` 全部 17 个目录逐项覆盖。

## 3. 网络检索记录

`web_search` 后端不可用；2026-12-31 以 `curl.exe` 实际抓取官方文档。

| 日期 | 目的 | URL | 状态/规模 | 关键结论 | 决策映射 |
|---|---|---|---|---|---|
| 2026-12-31 | Claude Code Hook 生命周期与决策控制 | `https://code.claude.com/docs/en/hooks`（200，2,809,962 B） | 官方文档 | 目录覆盖 UserPromptSubmit、PreToolUse/PostToolUse/PostToolBatch、Stop/StopFailure/Interrupt、任务等；含 decision control、updatedInput、Stop 决策控制与阻断后果 | 验证 Hook 决策控制、输入/输出改写、turn 终止点分层；不复制其全部事件名 |
| 2026-12-31 | AgentScope Hook 生命周期 | `https://doc.agentscope.io/tutorial/task_hook.html`（200，50,657 B） | v1.0 文档 | Agent/reasoning/acting/reply 生命周期 Hook | 验证步骤/请求/工具分层扩展；不引入 Python 运行时 |
| 2026-12-31 | OpenAI Agents SDK Runner | `https://openai.github.io/openai-agents-python/running_agents/`（200，275,005 B） | 在线文档 | Runner 单入口统一 lifecycle/config/guardrails/handoffs/tracing | 验证单一 loop 承载生命周期扩展；不采用 Python SDK |
| 2026-12-31 | PydanticAI Hooks | `https://ai.pydantic.dev/hooks/`（200，260,533 B） | 在线文档 | `before_run/after_run`、`before_model_request`、`before_tool_execute/after_tool_execute`、wrap/timeout/error hooks | 验证 before/after 与 wrap/error 分层；不采用 Python DI/Graph |
| 2026-12-31 | LangGraph 中断与持久化 | `https://docs.langchain.com/oss/python/langgraph/overview`（200，289,170 B） | 在线文档 | checkpointer/interrupt/fault tolerance 作为运行边界能力 | 验证扩展点需与恢复边界对齐；不引入图运行时 |

## 4. 外部 Agent 框架对比

| 框架 | 扩展机制 | 对 OpenCreative 的启示 | 不采用 |
|---|---|---|---|
| Claude Code | 全生命周期 Hook + decision control + updatedInput/Output + Stop 反馈 | 扩展点要能阻断/改写/重试且可观测；Stop 是唯一 turn 终止反馈点 | Node/TS 客户端 Hook 运行时与 HTTP/MCP Hook 形态 |
| AgentScope | reasoning/acting/reply Hook | 模型步前后与工具步前后分离，事件有明确阶段 | Python 运行时 |
| OpenAI Agents SDK | Runner lifecycle + guardrails + tracing | 扩展与可观测必须在统一 Runner 内 | Python SDK/Session 适配 |
| PydanticAI | run/model/tool hooks、wrap、timeout、error | `wrap` 与 `error` 分层；重试必须有显式失败语义 | Python DI |
| LangGraph | interrupt/checkpointer | 中断/恢复点应是持久边界 | 不引入图运行时 |
| DeepSeek Harness | `agent/pre-step`、`agent/request-finish`、`agent/turn-stopping` waterfall | PreStep 拒绝/注入；RequestFinish 重试/接纳；Stop 作为 turn stopping | 不重写事件溯源输入 claim；不造同义 TurnStopping |

## 5. 理论基础与标准映射

| 来源 | 核心结论 | 落地映射 | 边界 |
|---|---|---|---|
| Aspect-Oriented Programming（Kiczales 等，ECOOP 1997，DOI `10.1007/BFb0053381`） | 横切关注点通过拦截/编织在核心流程边界统一组合，避免散落 | Hook 作为模型/工具/步骤边界的横切扩展，核心 Loop 不内嵌业务策略 | 不引入动态代理/字节码编织；用显式 Port 与确定性顺序 |
| ReAct（arXiv:2210.03629） | 推理-行动-观察循环需要明确决策与停止条件 | PreStep 阻断单步、RequestFinish 决定接纳/重试、Stop 决定终止/续跑 | 不规定 Hook 协议 |
| Claude Code Hook 文档 | decision control 与 updatedInput/Output、Stop 阻断反馈是成熟语义 | `HookOutcome.retry`、`updatedOutput`、Stop 反馈续跑 | 仅借鉴行为语义，不复制实现 |

## 6. 候选组件成熟度矩阵

| 候选 | 采用/维护 | 功能匹配 | 结论 |
|---|---|---|---|
| 现有 `HookRegistry`/`EventListener`/`HookCommandRunner`/`HookScope`（本次复用） | 项目已实现并测试；参考 Claude Code/OpenClaw 监督模型 | 同步/后台 listener、命令 Hook、超时、并发、聚合、审计 | **继续复用**；只扩展事件/Outcome/配置 |
| `tokio`/`serde_json`/`regex`（现有） | 事实标准 | 异步等待、命令 Hook JSON、matcher | **复用**，不新增依赖 |
| 外部 Hook/事件总线 crate（如 `cordial`/`medium` 等） | crates.io 检索能力不匹配 | 无模型步/请求结算/审批/审计语义 | **不引入**：现有 HookRegistry 已覆盖核心能力，外部库需二次适配 |
| DeepSeek Cordis waterfall 框架 | 与本项目 Rust/端口/持久化模型不匹配 | 无 drop-in | **不引入**：只吸收 `pre-step`/`request-finish` 语义 |

## 7. 方案对比

### 7.1 方案 A（推荐）：补齐 4 个生命周期 Hook + 有界 RequestFinish 重试

- 新增 `PreStep`、`StepStarted`、`StepEnded`、`RequestFinish`（HookEvent 37→41）。
- `HookOutcome` 增加 `retry_reason`（可选），命令 Hook JSON 支持 `decision:"retry"`；Block > Retry > Allow > Continue 的聚合顺序显式定义。
- `PreStep`：在模型步上下文装配前触发，`Block` 终止 turn、`additionalContext` 注入本步提示词；不修改已落盘输入。
- `RequestFinish`：在成功模型响应后触发，`retry` 在配置上限内重跑同一 Step（有 context 注入则重建 packet，否则复用），`updatedOutput` 覆盖响应文本，`Block` 按 Hook 阻断终止 turn；超过上限返回 `hook_retry_exhausted`。
- `StepStarted`/`StepEnded`：在持久 Step 事件后作为观察 Hook 触发，监听器不可阻断/改写核心流程。
- `Stop` 保持为 turn-stopping 等价点；不新增重复事件。
- 新增 `hooks.request_finish_max_retries`（默认 1，0..=5）进入配置中心种子/解析/校验/测试。

### 7.2 方案 B：只补 `PreStep`/`RequestFinish` 不暴露 Step Hook

改动更小，但无法满足步骤生命周期审计/插件观察，且与新持久事件不一致；不采用。

### 7.3 方案 C：完整移植 DeepSeek waterfall 与 `TurnStopping`

需要事件溯源输入 claim（可改写未落盘消息）与 Cordis 风格中间件；与当前 SQLite 消息 append-only、现有 HookOutcome 不匹配，且 `Stop` 已覆盖 turn-stopping；风险大、收益重复，不采用。

## 8. 用户确认

- Default 模式仍无可用的选项式 ask-user-question 工具；按项目规则记录原因并采用推荐方案 A（与此前同类决策一致）。

## 9. 自我否定批评

1. **“新增 `TurnStopping` 才算对齐 DeepSeek？”** 不应。现有 `Stop` 已在自然完成后提供阻断+反馈续跑；新增 `TurnStopping` 会形成同义双事件与配置分叉。正确做法是在文档中明确映射，并把精力放在真实缺失的 `PreStep`/`RequestFinish`。
2. **“PreStep 应允许改写用户输入？”** 本项目的用户消息已经 append-only 落盘（Inbox 投递或 TurnStart 写入），改写会破坏消息/审计/事件一致性。因此 PreStep 只支持阻断与附加上下文注入；完整输入改写需事件溯源 Session Log 才能安全实现，列为后续。
3. **“RequestFinish retry 是否可能导致死循环？”** 必须配置化上限并在超限时 fail closed（`HookRetryExhausted`）；默认 1，最大 5，禁止无限重试。
4. **“RequestFinish 是否会破坏恢复语义？”** RequestFinish 在模型响应成功、`PostModelRequest` 观察之后、assistant/tool 落盘之前运行；retry 不落 assistant 消息，不消耗 `AgentRun` step 预算（同一逻辑 Step 内尝试）；有上下文变化才重建 packet，否则复用旧 packet，避免重复装配。
5. **“updatedOutput 是否可能伪造内容？”** Hook 是本地用户/插件可信扩展，已有 PostToolUse updatedOutput；RequestFinish 同样受 Hook 超时/失败策略约束；未配置 Hook 时无任何变化，且事件/消息仍按既有脱敏规则。
6. **“StepStarted/StepEnded Hook 是否应可阻断？”** 不应。持久事件已落库后阻断无法回滚，且会造成事件与执行不一致；只作为观察 Hook（Block 忽略并记日志），真正阻断点在 PreStep。
7. **“命令 Hook JSON 是否兼容？”** 只新增可选 `decision:"retry"` 与现有 `updatedOutput/updatedInput/additionalContext` 字段；未声明新字段的旧命令 Hook 行为不变。
8. **“是否重复造轮子？”** 复用现有 HookRegistry/命令 Hook/聚合器，不引入新依赖；仅扩展领域枚举、payload、配置键与 loop 接线。

## 10. 实现边界、风险与不采纳项

- 目标：4 个 Hook 事件、`HookOutcome` retry、命令 Hook retry、`StepPayload`/`ModelPayload.content_chars`、`hooks.request_finish_max_retries` 配置、model_step/step_events 真实接线、测试与文档。
- 非目标：事件溯源输入 claim 改写、TurnStopping 同义事件、流式工具、Session Log 重写、HTTP/MCP Hook 传输。
- 风险：新 Hook 事件改变 `HookEvent::ALL` 与配置校验测试中的事件/种子数量；`RequestFinish` retry 需避免重复 `PostModelRequest`/成本记账；`PreStep` 阻断不得产生 StepStarted/StepEnded；`StepEnded` 观察 Hook 不得影响失败/取消返回值。
- 回滚：Hook 扩展与配置种子同属本提交；开发期 0.x 允许破坏性刷新 baseline；不需要旧库兼容。

## 11. 验收与回归计划

- 单元/集成：
  - PreStep 注入上下文影响本步提示词；PreStep 阻断不调用模型、不写 StepStarted/StepEnded；
  - RequestFinish retry 在同一 Step 内重试且不超过配置上限；超限返回 `hook_retry_exhausted`；retry 不写 assistant/tool 消息，但每次实际模型尝试按真实 usage 记账；`updatedOutput` 改写最终答复；Block 终止；
  - StepStarted/StepEnded 观察 Hook 收到正确 step/model/status/outcome；
  - `Stop` 继续覆盖 turn-stopping 反馈续跑回归；
  - 命令 Hook 解析 `decision:"retry"` 与既有 block/allow/updatedOutput；
  - 配置种子/解析/非法值拒绝与 hook_config 测试更新。
- 既有回归：`hook_config`、`hook_event_wiring`、`s20_hooks_lifecycle`、`hook_scope_unification`、`runtime_p2`、`domain_tool_hooks`、`model_step`/`recovery` 全量通过。
- 门禁：fmt、workspace Clippy、workspace tests、`cargo xtask schema --check`、`cargo xtask check`。

## 12. 实施结果（2026-12-31）

- **Hook 事件**：`HookEvent` 37→41，新增 `PreStep`、`StepStarted`、`StepEnded`、`RequestFinish`；`HookEvent::ALL`、解析、稳定名与审计指标同步。
- **负载与结果**：新增 `StepPayload`（`HookPayload::Step` 与 JSON/`match_value`）；`ModelPayload` 增加 `content_chars` 且不携带完整响应正文；`HookOutcome` 增加 `retry_reason` 与 `with_retry/retry_reason`，聚合顺序 `Block > retry > Allow > Continue`；命令 Hook 支持 `decision:"retry"`。
- **AgentLoop 接线**：`model_step` 在上下文装配前触发 `PreStep`（阻断/注入上下文）；成功响应经 `PostModelRequest` 后触发 `RequestFinish`，实现有界 retry、`updatedOutput` 覆盖与 Block；`StepStarted`/`StepEnded` 作为只读观察 Hook 统一在 `driver/step/events.rs` 持久事件写入后触发；`Stop` 保持 turn-stopping 等价点；超限返回 `HookRetryExhausted`（`hook_retry_exhausted`）。
- **配置**：新增 `hooks.request_finish_max_retries`（默认 1，0..=5），同步配置键常量、种子、运行时解析与校验（配置总数 222→223）。
- **测试**：新增 `tests/hook_waterfall.rs`（PreStep 注入/阻断、RequestFinish 重试/上限/改写/阻断、步骤观察、命令 Hook retry）；更新 `hook_config.rs`（9 条种子/覆盖/非法值）与 `testing/hooks.rs` 全事件覆盖；现有 Hook/Stop/模型恢复/Step 回归通过。
- **已执行验证（2026-12-31）**：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check` 与 `cargo xtask check` 全部通过。
