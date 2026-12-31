# 调研与决策：AgentLoop 步骤脊柱与执行组织（对标成熟 Agent）

- 日期：2026-12-31
- 关联需求/ADR/RFC/设计：`docs/design/harness/37-AgentLoop步骤脊柱与执行组织.md`、`docs/adr/0046-agentloop-step-spine.md`
- 关联规则：`AGENTS.md` 第 9、10、16 节；项目 Skill `technical-selection-research`
- 调研结论：OpenCreative 并不缺功能，缺的是**统一的 Turn/Step 执行脊柱**。成熟 Agent（DeepSeek Harness、OpenCode、Codex、OpenClaude、rig）都把“一次模型请求 + 它的工具调用”建模为一个**逻辑 Step**，并在 Step 生命周期内集中完成：上下文/工具快照、请求前检查、流式/非流式响应、重试与恢复决策、工具批次、工具结果配对结算、步骤结束事件。本轮采用方案 A：在不重写 `AgentRun`、数据库与 Provider 的前提下，引入逻辑 Step 编排、`StepStarted/StepEnded` 持久事件与上下文指纹、步骤级工具快照绑定、重试上下文复用，以及未完成工具调用的合成结果结算（live 取消/失败与启动崩溃恢复），并拆分超限文件。全量事件溯源 Session Log、流式工具执行列为后续阶段。

## 1. 问题与约束

### 1.1 现状审计（为什么感觉“散装”）

1. **没有逻辑 Step 概念**：`AgentRun` 把模型调用与工具批次拆成两个状态迁移；`run_loop` 直接 `match next_step()` 分别调用 `model_step`/`tool_step`。UI/审计只能看到 `TurnStarted/AssistantMessage/ToolCall*/TurnCompleted`，没有 `StepStarted/StepEnded` 这一层；看不到“这一步模型看到了什么工具/提示词、这一步产出了什么、耗时多少”。
2. **模型所见没有留痕**：系统提示词、工具 schema、记忆/Skill/指令/目标/Todo 在每一步重新拼装，只有消息被持久化；没有记录本步的提示词指纹、工具集合、上下文统计与压缩状态，排查“模型为什么这样答”只能靠猜。
3. **步骤内工具快照不固定**：工具定义从实时 `ToolRegistry` 读取两次（上下文装配一次、执行一次）。MCP 动态刷新、插件注册/卸载或 scope 变化可能让模型看到的工具与真正执行的工具不是同一个集合/实现。
4. **重试语义不统一**：Provider 层 `RetryingProvider`、driver `recovery_step`、`model_step` 内 empty/truncated/fallback 分支与 `context_step` 压缩各自决策；`model_step` 重试时会重新装配上下文，可能引入新的工具/技能/指令，破坏“同一步重试”的稳定性。
5. **失败/取消留下未配对工具历史**：模型返回工具调用后 assistant 消息先落库，工具执行中取消/失败时只记录已完成结果，未执行或结果未知的 tool call 没有对应 tool_result。下一轮 Provider 会面对不配对历史（Anthropic/OpenAI 均要求配对），这是功能性缺陷。
6. **崩溃恢复只标记失败**：`recover_incomplete` 将未完成 run 标记 `recovered_after_crash`，但不会为快照中的 `pending_tool_calls` 补齐结果；重启后的历史仍可能断裂。
7. **模块边界拥挤**：`driver/turn_lifecycle/start.rs`（426 行）与 `driver/tool_step.rs`（409 行）超出 400 行上限，阶段逻辑、持久化与工具批处理混在一起，进一步加重“各自为战”的观感。

### 1.2 必须遵守的不变量

- `oc-agent` 保持纯状态机、无 IO、可序列化；`oc-core` 是唯一组合根/IO 适配层；`oc-protocol` 是协议唯一事实源，0.x `PROTOCOL_VERSION` 固定 `0.1.0`，破坏性事件枚举直接更新 schema 与生成物。
- 现有消息/事件/快照只追加与事务原子性不破坏；不引入旧协议兼容分支与兼容别名。
- 不新增依赖；不修改默认系统提示与默认工具 schema（避免 cassette 失配）。
- 单文件 ≤400 行、单函数体 ≤50 行、测试文件 ≤500 行；公共 API 与关键不变量必须有中文文档注释。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号使用 `git -C references/<project> rev-parse --short=10 HEAD` 核对。

| 项目 | 提交号 | 相关性 | 组织方式证据 | 关键设计/算法 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| deepseek-harness | `e018ed8b99` | 最高（本轮主参考） | `docs/architecture.zh.md`、`docs/agent-lifecycle.zh.md`、`packages/core/agent-loop/README.zh.md`、`packages/core/agent-loop/src/{agent,inbox,runtime-context,assistant-stream}.ts`、`packages/core/agent-loop/tests/{loop,contract-regressions,cancel}.spec.ts` | **Turn → 多个 Step；Step = 一次模型请求 + 它的工具调用**。驱动 `ReactLoopAgent` 统一收件箱领取、`agent/pre-step` 瀑布（接纳/拒绝/改写输入）、固定 `ToolStep` 与模型选择、`step/start` → `request/header`/`request/context` → 流式 `assistant/message`/`assistant/attempt` → `tools.execute`（独占屏障 + 有界滚动池、按模型顺序提交 `tool/call`/`tool/result`）→ `step/end`；natural stop 后 `agent/turn-stopping`；失败步骤为未完成工具调用补齐 `TOOL_OUTCOME_UNKNOWN`/`TOOL_NOT_STARTED` 结果；恢复/取消保留已流式文本；`deriveMessages()` 从仅追加 Session Log 派生模型历史（模型可见即已记录）；inbox 投影处理 claim/return | **采用**：Turn/Step 语义、步骤开始/结束持久边界、步骤级工具/模型快照、失败工具调用合成结果（live + crash）、压缩后重建语义、重试复用已捕获上下文；**不采用（本轮）**：完整事件溯源 Session Log 与全量 `system/message`/`request/header`/`assistant/attempt` 表（列为下一阶段） |
| opencode | `b12e47f12d` | 最高 | `packages/core/src/session/runner/{index,llm,step,retry}.ts`、`session/context.ts`、`session/compaction*.ts`、`session/inbox.ts` | `SessionRunner.drain` 以 `Position::{Fresh,Continue,BetweenTurns}` 统一驱动续跑；`reach` 决定边界可领取 steer/control/input；每步 `SessionContext.select` 固定会话/agent/指令/工具快照，`load` 加载模型与历史；`compaction.compact` 在每步前执行、空闲时 `precompute`；`SessionStep.attempt` 同时消费模型流与执行工具（`ToolCallCompleted` 即启动工具 fiber），`Outcome` 显式区分 `Completed/Retry/RecoverFull/Compacted/TrimMedia/RequireSignature/OutputLimit/EmptyResponse`；drain 开局结算 stale compaction/tool call | **采用**：逻辑 Step、每步固定工具/上下文快照、Step 结束事件、统一 Step Outcome 思路、stale/失败工具结算、压缩与 Step 绑定；**不采用（本轮）**：Effect 运行时、流式工具执行（需要可更新 assistant 行/StepAttempt 表）、`SessionModelTransport` 重放缓存 |
| codex | `c38deaad74` | 最高 | `codex-rs/core/src/session/{turn,turn_context,step_context,input_queue,async_compaction,turn_input}.rs`、`session/compaction_replacement.rs`、`session/rollout_budget.rs` | `run_turn` 在 `TurnContext` 下循环：每步捕获 `StepContext`（模型、权限、工具、环境、指令快照），在采样前/中/后分别执行 pre/mid/post compaction；`pending input`/steer 在步骤边界被 drain 并走统一输入记录；`run_sampling_request` 处理流式 item 与工具调用；turn completion hooks、usage/budget 结算；重启时从未完成快照恢复并拒绝重放非幂等工具 | **采用**：每步 `StepContext` 固定、步骤边界统一处理输入/steer、步骤前/中/后压缩挂点、完成钩子与预算结算；**不采用（本轮）**：异步后台压缩、远程压缩、完整 rollout 重建 |
| openclaude | `02223d95c6` | 高（Claude Code 行为代理） | `src/query.ts`、`src/query/{transitions,stopHooks,tokenBudget,toolFailureLoopGuard}.ts`、`src/services/tools/{StreamingToolExecutor,toolOrchestration,toolExecution}.ts`、`src/utils/processUserInput/processUserInput.ts` | `queryLoop` 统一处理消息输入、snip/microcompact/auto-compact 三级上下文治理、模型流与 `StreamingToolExecutor` 并行：工具块一到即入队，并发安全并发、非并发独占，结果按模型顺序输出；流式回退时 `discard()` 中止并合成错误；Stop Hook/Goal 续跑/工具失败环/步数限制都在同一循环转换中 | **采用**：逻辑 Step = 流式模型 + 工具执行、工具结果按模型顺序提交、失败/取消合成工具结果、上下文压缩挂点前移；**不采用（本轮）**：流式执行器（需要可更新 assistant 状态与安全的副作用回滚语义） |
| rig | `96958b725c` | 高（Rust 架构） | `crates/rig-agent/src/agent/{engine,runner,hook,completion,tool}.rs`、`crates/rig-core/src/tool/footprint.rs` | sans-IO `AgentRun` 状态机 + driver；driver 在模型调用前固定 `ToolCatalog`/advertised tools 并写入 run；HookStack 在 run/model/tool 边界组合；工具并发按 `Touches` 资源脚印冲突等待，结果按调用顺序提交；usage/settlement 与重试（invalid tool/malformed args）有明确状态 | **采用**：逻辑 step 驱动模型+工具、固定工具快照与执行绑定、Hook 组合、结果顺序提交、usage 结算；**不采用**：全工具 `Touches` 资源脚印（保留后续扩展点） |
| qwen-code | `b41dd7011d` | 中 | `packages/core/src/core` 查询循环/压缩/命令相关实现（前序调研已核对） | 统一 query loop、命令与 skills、压缩与历史管理 | 借鉴 Step/查询循环边界与命令组织；不复制具体实现 |
| cline | `9989d14323` | 中 | `sdk/packages/shared/src/tools`、`sdk/packages/llms`、`docs/customization/hooks.mdx` | 工具创建与 Hook 生命周期、SDK 任务执行 | 借鉴工具管线/Hook 分层；不采用其 UI/Node 运行时 |
| crush | `815e0190c7` | 中 | `internal/hooks/*`、`internal/session`、`internal/agent` 相关实现（前序调研） | Go 会话/工具/Provider 分层与并行 Hook | 借鉴 Hook 聚合与工具执行边界；不采用 Go 运行时 |
| pi | `a6f957f279` | 中 | `packages/agent/src/{agent-loop.ts,types.ts}`、`packages/coding-agent/src/core/agent-session.ts` | `agent-loop.ts` 双层循环（外轮询 steer、内 step）、before/after tool call Hook、agent-session 负责队列/扩展 | 借鉴双层循环与 steer 边界；不采用扩展 API 形态 |
| grok-build | `2bdd1d6a63` | 中 | `crates/codegen/xai-grok-shell/src/session/*`、goal/compaction 相关 crate | 会话 loop、goal/compaction reseed、事件分类 | 借鉴 Turn 终止分类与 compaction 后状态恢复；不采用其协议细节 |
| gemini-cli | `65067659da` | 中 | `packages/core/src/core` 查询循环/工具调度/压缩（前序调研） | 主循环与工具调度、上下文管理、Hook 集成 | 仅作对照，不采用 TS 运行时 |
| minimax-code | `83d6ef829e` | 中 | `packages/agent-core/src/pi-turn-runner/*`、`packages/agent-loop/src/*`（前序调研） | 媒体/请求预算、turn runner、队列/调度服务 | 借鉴请求媒体预算与 runner 边界；不采用其 UI/扩展体系 |
| openhands | `d013c64a6b` | 低 | `openhands/events`、`openhands/core`、`openhands/runtime` | 事件流驱动运行时与会话 | 仅参考事件驱动分层；不采用远程 runtime |
| aider | `5dc9490bb3` | 低 | `aider/coders`、`tests/basic` | 单 loop Coder/RepoMap，无统一 Step 事件 | 已检查排除：缺少多步骤/工具快照机制 |
| goose | `bdaead1654` | 低（用户已降权） | `crates/goose` 会话/extension 相关（已检查） | 单会话执行器、扩展命令 | 已检查排除，不作为主设计依据 |
| system-prompts-leaks | `b805324127` | 非实现 | 提示词语料 | 无运行时实现 | 已检查排除，仅提示词研究 |

> `references/` 全部 17 个目录逐项出现；不相关/低相关项目写明排除依据。

## 3. 网络检索记录

`web_search` 不可用；以下均于 2026-12-31 使用 `curl.exe` 实际抓取并记录 HTTP 状态。

| 日期 | 查询词/目的 | 来源 URL | 版本/日期 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | AgentScope Agent/Hook/Tool 生命周期（外部框架 #1） | `https://doc.agentscope.io/tutorial/task_agent.html`（200，72,956 B）、`task_hook.html`（200，50,657 B）、`task_tool.html`（200，82,976 B） | AgentScope v1.0 在线文档 | ReAct Agent 采用 reasoning/acting 循环；Hook 提供 pre/post reasoning/acting 与 reply 生命周期；Toolkit 统一工具 schema 与执行 | 验证“模型步前后 + 工具步前后”的统一生命周期抽象；不引入 Python 运行时 |
| 2026-12-31 | OpenAI Agents SDK Runner/Tools（外部框架 #2） | `https://openai.github.io/openai-agents-python/running_agents/`（200，275,005 B）、`.../tools/`（200，273,857 B）、`.../sessions/`（前轮 200） | 在线文档 | Runner 统一驱动 agent loop、工具调用、guardrails、handoff、session 持久化与 tracing；tool 执行与错误处理在 Runner 内统一编排 | 验证 Runner 单入口与“工具/会话/追踪”统一编排；不照搬 Python API |
| 2026-12-31 | PydanticAI Hooks / Message History（外部框架 #3） | `https://ai.pydantic.dev/hooks/`（200，260,533 B）、`message-history/`（200，458,085 B） | 在线文档 | `before_run/after_run`、`before_model_request`、`before_tool_execute/after_tool_execute`、`on_run_error`；消息历史负责输入合并与持久化 | 验证 run/model/tool 全 phase hook 与历史派生边界 |
| 2026-12-31 | LangGraph 架构（外部框架 #4） | `https://docs.langchain.com/oss/python/langgraph/overview`（200，289,170 B） | 在线文档 | 图状态 + checkpoint + 可控循环/中断恢复 | 验证 checkpoint/恢复优先于散装内存状态；不引入 Python 图运行时 |
| 2026-12-31 | Anthropic Building Effective Agents（工程报告） | `https://www.anthropic.com/research/building-effective-agents`（200，226,935 B） | Anthropic，2024 | 区分 workflow 与 agent，强调简单可组合、明确停止条件与可观测性 | 支持“单一 runner + 明确 Step 边界”，不造通用工作流引擎 |
| 2026-12-31 | ReAct / CoALA / AgentScope 论文 | `https://arxiv.org/abs/2210.03629`（200）、`https://arxiv.org/abs/2309.02427`（200）、`https://arxiv.org/abs/2402.14034`（200） | Yao 2022；Sumers 2023；AgentScope 2024 | 推理-行动交替；工作/长期记忆与行动空间分层；多 Agent 消息/工作流 | 映射到 Step（模型+工具）、上下文快照、跨步骤记忆/压缩 |

## 4. 外部 Agent 框架对比

| 框架 | 核心组织机制 | 对 OpenCreative 的启示 | 不采用项 |
|---|---|---|---|
| AgentScope | ReAct reasoning/acting + Hook/Middleware + Toolkit | 生命周期 hook 按模型步/工具步分层；验证 Step 边界 | Python 运行时、Middleware 包结构 |
| OpenAI Agents SDK | 单一 Runner 统一 loop、工具、会话、guardrails、tracing | Runner 必须是一个入口，工具与事件归它编排 | Python SDK、handoff 语义 |
| PydanticAI | 细粒度 run/model/tool hooks + message history | 每个 phase 有明确前后扩展点；历史是上下文来源 | Python graph/依赖注入 |
| LangGraph | 状态图 + checkpoint + 可中断恢复 | 恢复/中断优先由持久状态驱动，而非组件各自为战 | 引入通用图运行时 |
| DeepSeek Harness | Turn/Step + 仅追加 Session Log + pre-step/request-finish/turn-stopping + ToolStep | 本轮目标架构的主要参照：Step 边界、工具快照、模型可见即已记录、失败工具结果配对；事件溯源全量落地放入后续阶段 | 全量插件/Cordis 框架、完整事件溯源重写（超出本轮） |
| rig-core | sans-IO 状态机 + driver + HookStack + 固定工具目录 | 保持 `AgentRun` 纯状态机，driver 负责所有 IO/快照/结算 | 全工具资源脚印 |

## 5. 理论基础与标准映射

| 来源 | 核心结论 | 落地映射 | 边界 |
|---|---|---|---|
| ReAct（arXiv:2210.03629） | 推理与行动交替，观察进入下一步 | Turn 内一个 Step 包含一次模型观察与它引发的工具行动；Step 结束事件把观察-行动闭环显式化 | 不规定事件协议 |
| CoALA（arXiv:2309.02427） | 工作记忆/长期记忆/行动空间分层 | 上下文快照记录本步模型可见的提示词/工具/记忆/技能规模；长期记忆仍通过召回片段进入工作记忆 | 非工程规范 |
| AgentScope 论文（arXiv:2402.14034） | 多 Agent 消息与工作流分层 | 对比外部框架生命周期；OpenCreative 保持单 Agent Step 脊柱，多 Agent 作为外层策略 | 不引入其消息总线实现 |
| Anthropic Building Effective Agents | 简单可组合、明确停止条件、可观测 | 以显式 Step 生命周期和失败结算替代隐式循环；保留 Stop Hook/预算停止 | 不含 Rust 工程细节 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | 采用/维护 | 本轮结论 |
|---|---|---|---|---|
| `ring`（已用） | workspace 锁定 | ISC/Apache-2.0/MIT | Rust 生态事实标准密码库；项目已用于 Prompt Cache 指纹 | **复用**：Step 提示词 SHA-256 指纹，不新增依赖 |
| `tokio`（已用） | workspace 锁定 | MIT | 异步标准库 | **复用**：步骤取消/超时/流消费 |
| `serde_json`（已用） | workspace 锁定 | MIT/Apache-2.0 | 事实标准 JSON | **复用**：Step 事件 payload |
| `SeaORM`/SQLite（已用） | workspace 锁定 | MIT/Apache-2.0 | 项目现有 DDD 持久层 | **复用**：不新增表；Step 事件写入既有 `events` 表 |
| 通用 agent-loop crate（如 `agent-loop` 生态） | 未采用 | — | 未发现与现有 `AgentRun`/端口/工具管线/审批/沙箱匹配的 Rust drop-in | **不引入**：仅吸收组织模式；`AgentRun` 与 driver 继续自研领域编排 |
| 事件溯源框架/工作流引擎 | 未采用 | — | 与当前 SeaORM 事件/快照模型和产品边界不匹配 | **不引入**：本轮保持 append-only `events` 表增量演进 |

**复用/自研边界**：本轮不新增 crate；仅新增领域编排类型与事件、工具快照绑定、合成工具结果结算；Prompt 指纹复用 `ring`；工具执行继续复用 `ToolExecutor` 策略/审批/沙箱管线。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）**：在现有 `AgentRun` + driver 上引入**逻辑 Step**：`run_loop` 把“一次 CallModel + 随后的 CallTools”包成一个 Step；新增 `StepStarted/StepEnded` 持久事件（含提示词指纹、工具/消息/预算统计与状态）；`ModelTurnPacket` 固定 `StepToolCatalog`，工具执行通过 `ToolBinding` 绑定同一快照；重试复用已准备上下文（仅在 compaction/模型切换/续写时重建）；工具失败/取消时对未完成工具调用写入合成结果（区分 `not_started`/`outcome_unknown`），崩溃恢复同样补齐；拆分 `start.rs`/`tool_step.rs` 超限文件。
2. **方案 B**：完整重写为 DeepSeek Harness 式事件溯源 Session Log（`turn/start|end`、`step/start|end`、`user/message`、`system/message`、`assistant/message|attempt`、`tool/call|result`、`request/header|context` 全部持久化，`deriveMessages()` 投影），同时支持流式工具执行。收益最高，但需要新增/重建消息投影、迁移所有测试/UI/SDK、修改压缩/恢复/分叉/检查点，超出本批安全边界。
3. **方案 C**：只补 UI/遥测字段或只加日志，不改执行顺序、工具快照与失败结算。无法解决“散装”和配对历史缺陷，不采用。

### 7.2 推荐方案

- 推荐并实施：**方案 A**。
- 理由：
  - 直接补齐成熟 Agent 最核心的组织单元（逻辑 Step）与可观测边界，同时保持 `oc-agent` 纯状态机、`oc-protocol` 生成链路与现有持久化/恢复/审批/沙箱完整；
  - 工具快照绑定与缺失工具结果结算修复实际正确性问题（动态工具漂移、取消/崩溃后配对断裂）；
  - 改动可在少量提交内逐步验收，并保留向方案 B 演进的路径（Step 事件/工具快照/合成结果命名与语义可直接映射到完整 Session Log）。
- 不采用项与后续：不引入工作流引擎/插件框架/新依赖；不做完整事件溯源重写；不实现流式工具执行（需要可更新 assistant 流式状态/step attempt 持久化，列入下一阶段）。

## 8. 用户确认

- 确认方式：Default 模式无可用的选项式 ask-user-question 工具；用户明确要求“深度调研这些优秀 agent 的组织方式然后将我们的功能组织得他们一样流程好用”，并要求先 push 当前成果。按规则记录后采用推荐方案 A，调研/设计/ADR 全量留痕。
- 关联 ADR：`docs/adr/0046-agentloop-step-spine.md`。

## 9. 自我否定批评

1. **“只加 Step 事件算不算表面功夫？”** 不是。本次同时改变执行顺序（逻辑 Step 包住模型+工具）、工具快照绑定（执行使用同一快照）、失败/崩溃工具结果配对与重试上下文复用；事件只是把这些真实语义暴露出来。但仍未达到 DeepSeek 的“模型可见即完整已记录”，所以设计明确将完整 Session Log 列为后续，不 pretend 已完成。
2. **“为什么不直接抄 DeepSeek 架构？”** 其事件溯源内核要求将消息表、压缩、分叉、检查点、UI 投影全部改为事件派生，迁移面远超本轮；且其 Cordis/TS 生态与本项目 Rust/SeaORM/DDD 边界不同。我们吸收其 Turn/Step/工具快照/失败结算/模型可见记录思想，用本项目类型实现，不复制代码。
3. **“工具快照是否破坏 deferred tool 自动激活？”** 快照包含本步允许的全部已注册工具（含 deferred），可见 schema 仍按 activation 过滤；模型直接调用 deferred 工具仍可执行并激活，但执行始终落在同一步快照的工具实例上，不会因 MCP 刷新漂移。
4. **“合成工具结果会不会伪造成功？”** 不会。合成结果 `is_error=true`，状态区分 `not_started` 与 `outcome_unknown`，内容明确提示结果未知/未执行，不自动重试非幂等操作；`AgentRun` 仍以错误/取消结束，不伪造成完成。
5. **“StepStarted 只存元数据，能否定位模型差异？”** 能定位提示词版本（SHA-256）、工具集合、消息数、token 估算、压缩状态和模型；完整 prompt 正文仍可从消息/配置/指令/Skill 复原（除非外部文件变更），后续可通过 request snapshot 进一步固化。
6. **“为何不改默认工具/提示词？”** 保护 cassette 与已审核行为；Step 事件是新增可观测性，不改变模型请求内容。

## 10. 实现边界、风险与不采纳项

- 目标：Step 逻辑编排与 `StepStarted/StepEnded` 持久事件；`StepToolCatalog` + `ToolBinding` 工具快照；重试上下文复用；live/崩溃未完成工具结果结算；模块拆分与测试。
- 非目标（后续）：完整事件溯源 Session Log 与 `deriveMessages` 替换；流式模型+工具并发执行；`agent/pre-step`/`request-finish`/`turn-stopping` 全量 waterfall 扩展点；`SessionRunner.drain` 全量调度统一；异步 background compaction；完整微压缩/snipping 分级。
- 风险：新增事件枚举需重新生成 schema/TS 生成物；事件顺序需保持 TurnStarted → StepStarted → Assistant/Tool → StepEnded → TurnCompleted；取消路径必须确保 StepEnded 与合成结果都落库；快照绑定需兼容 deferred 工具与 MCP 动态刷新；崩溃恢复测试需覆盖配对历史。

## 11. 验收与回归计划

- 单元/集成测试：
  - 文本 Step 与工具 Step 均产生配对 `StepStarted/StepEnded`，payload 含 step/model/指纹/工具/消息/token 统计与状态；
  - 工具执行绑定步骤快照（注册表在步骤中变更不影响已捕获工具；快照外调用被拒绝为工具错误）；
  - 重试时上下文快照复用（仅在需要重建时刷新）；
  - 取消/失败时未完成工具调用获得合成错误结果且历史配对；崩溃恢复为快照 pending 工具调用补齐结果；
  - 既有 `turn_stage_metrics`、`harness_recovery`、`tool_search`（deferred 直接调用）、`provider_*`、全量 workspace 测试通过；
  - `cargo xtask schema` 生成物同步、`cargo xtask check` 通过。

## 12. 实施结果（2026-12-31）

- **Step 编排**：新增 `driver/step/{mod,events,settlement}.rs`；`run_loop` 的 `CallModel` 内部完成模型请求、`AgentRun::CallTools` 与工具批次，顶层出现 `CallTools` 视为不变量错误。
- **持久事件**：`oc-protocol` 新增 `StepStarted`/`StepEnded`，同步事件常量、SeaORM 映射、投影折叠与 `protocol.schema.json`；`StepStarted` 只记录提示词 SHA-256 与上下文统计，不写提示词正文或工具参数。
- **工具快照**：新增 `PinnedTool`/`StepToolCatalog` 与 `ToolBinding::{Pinned,Registry,Unavailable}`；执行器对步骤快照外调用 fail-closed，不回退实时注册表。
- **状态一致性**：`finish_text_response`、`finish_tool_response`、`apply_tool_result` 改为先克隆 `AgentRun` 并在 UoW 成功后提交内存状态；`StepEnded` 仅在 `StepStarted` 已写入后产生；工具结果提交失败由 Step 结算写入 `outcome_unknown`。
- **恢复交互**：崩溃恢复为 pending 工具调用补齐合成结果；对同 run 仍待回答的 `ask_user_question` 跳过合成结果以避免覆盖真实答案，问题恢复/过期路径补齐配对结果。
- **模块拆分**：`turn_lifecycle/start.rs` 拆为 `start/{mod,persist}.rs`；`tool_step.rs` 拆为 `tool_step/{mod,apply,hints,persist,request,instruction_hints}.rs`；拆分后 driver 模块最大文件低于 400 行上限。
- **测试**：新增 `tests/step_lifecycle.rs`、`tests/step_tool_binding.rs`、`tests/harness_recovery.rs` 用例与 `src/testing/tool_snapshot.rs`，并调整 `tool_result_atomicity`、`budget_limits`、`subagent*`、`question_recovery` 断言以覆盖新配对/快照语义。
- **已执行验证**：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test -p oc-core --offline`、`cargo test --workspace --offline`、`cargo xtask schema --check` 与 `cargo xtask check` 全部通过。
