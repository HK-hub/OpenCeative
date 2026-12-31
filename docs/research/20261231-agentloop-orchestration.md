# 调研与决策：AgentLoop 编排与 Harness 一体化

- 日期：2026-12-31
- 关联需求：用户反馈“功能虽多但像散装，各功能未在 AgentLoop 中串联、组装、联动”
- 关联规则：`AGENTS.md` 第 9、10、16 节、`docs/rules/reference-research.md`
- 关联设计：`docs/design/harness/34-AgentLoop编排与Harness一体化.md`
- 关联 ADR：`docs/adr/0043-agentloop-orchestration.md`
- 调研结论：推荐方案 A——以统一组合根（`AgentLoopFactory`）+ 幂等策略管道 + 完整 `HookScope` + 显式 Turn 阶段与遥测 + Goal/Inbox 公平性修复，把现有端口与子系统编排成一条一致、可观测、可扩展的 Turn 流水线；不新增通用中间件框架、不新增外部依赖、不改变 `AgentRun` 纯状态机边界。

## 1. 问题与约束

### 1.1 现状审计（基线 `431f19b`）

1. **Loop 装配路径不统一**：`StateMachineAgentLoop`（`crates/oc-core/src/harness/driver/state_machine.rs`）持有 38 个端口；`LoopRuntime`（`runtime.rs`）已集中持有 25 个共享端口，但 `from_harness` 仍逐字段拷贝，`with_runtime` 每次重新构造 `ToolExecutor`，`new` 走 `LoopRuntime::for_repositories` 默认运行时（无检查点、无 live settings、无组合根指令加载器配置）。生产代码存在 8 处不同构造路径（`background/notification.rs`、`cron/scheduler/execution.rs`、`team/delivery.rs`、`subagent/notification.rs`、`subagent/child.rs`、`team/worker.rs`、`harness/assembly/harness.rs::spawn_resume_turn`、`agent/core.rs`）。
2. **策略管道重复包裹**：`harness/assembly/builders.rs::build_policy` 产出 `PolicyPipeline::builtin(PermissionPolicyEvaluator)`，而 `driver/assembly.rs::build_loop_executor` 又执行一次 `PolicyPipeline::builtin(deps.policy)`；注入 turn/子代理/团队成员循环会评估两次护栏与规则管道，且与普通 turn 使用的 `harness.executor` 并非同一实例。
3. **执行器实现重复**：`assembly/builders.rs::build_executor` 与 `driver/assembly.rs::assemble_executor` 是两套并行装配逻辑（环境解析器、结果策略、权限规则写入、shell resolver 等），容易随演进漂移。
4. **HookScope 不一致导致匹配静默失效**：`driver/stop_hooks.rs`、`turn_lifecycle/start_hooks.rs`、`subagent/manager/mod.rs`、`background/notification.rs`、`subagent/notification.rs`、`team/delivery.rs`、`cron/scheduler/execution.rs`、`rpc/handlers/compact.rs`、`hooks/registry.rs::end_active_sessions` 构造的 `HookScope` 只带部分字段（缺 mode/profile/model/provider/protocol）。监听器按这些维度匹配时，Stop/SessionStart/UserPromptSubmit/Subagent/Notification/Compact/SessionEnd 等事件不会命中。
5. **Turn 阶段缺少统一观测与显式边界**：turn 流程分散在 `turn_lifecycle/`、`context_step/`、`model_step/`、`tool_step.rs`、`recovery_step.rs`、`stop_hooks.rs`、`loop_runner.rs`；只有 `turn` 与 `model.call` span，没有阶段级耗时/状态指标，难以对照其他 Agent 定位“卡在哪个阶段”。
6. **Goal 续跑与持久 Inbox 饥饿**：`turn_lifecycle/mod.rs::run_turn_internal` 在 `next_goal_prompt` 返回续跑提示时直接开始下一轮 `run_single_turn`，不检查 `session_inbox` 是否存在 pending 项；用户排队/引导消息可能被长目标链持续推迟。
7. **子系统联动**：memory/skills/todo/goal/compaction/checkpoint/question/team/cron/background/MCP 均已实现，但入口、作用域、构造路径各自为战；缺一张可核对的“组件 → 阶段 → 端口 → 配置 → 事件/Hook → 持久化/恢复”矩阵。

### 1.2 约束与不变量

- 依赖方向：`oc-protocol <- oc-agent <- oc-core <- oc-cli`，`oc-protocol <- oc-plugin-api <- oc-core`，`oc-protocol <- oc-client`；`oc-agent` 保持纯状态机（无 IO、可序列化、可恢复）。
- `oc-core` 是唯一组合根与唯一允许持有 IO 适配器的 crate；领域层只依赖端口。
- 禁止复制 `rig` 或任何第三方源码；只吸收设计模式并用本项目类型实现；不引入新依赖。
- 不改变现有默认工具 schema、系统提示装配顺序、消息追加顺序与事件顺序，避免 `evals/cassettes` 回放失配。
- 0.x 开发期不做内部兼容：重构直接替换全部调用方，不保留旧类型/旧别名/转发层。
- 单文件 ≤400 行（目标 ≤300）、函数 ≤50 行、嵌套 ≤4、参数 ≤5；公开 API 中文 `///` 文档；无魔法字符串。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31。以下覆盖 `references/` 下全部 17 个项目。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490` | 中 | `references/aider/aider/coders/base_coder.py`（`run`/`run_one`/`send_message`） | 单 Coder 循环：`run` 外层 `while` + `run_one` 处理一条输入、编辑格式策略、命令分发 | Python、LiteLLM、git 仓库映射；pytest | 借鉴“外层会话循环 vs 内层单输入处理”的层次；不适用其单体 Python Coder 结构与直接 shell 执行，缺少持久化/恢复边界 |
| claude-code | `ff48a07` | 高（闭源代理） | `references/claude-code/mods/agents-md/hooks/names/main-loop.ts`；实际行为以 `references/openclaude` 为代理 | 主循环 + 多类 Hook + 子代理/技能/消息队列（闭源，仅类型/文档/模组） | TypeScript；无完整可编译源码 | 借鉴其“主循环 + 分阶段 Hook + 消息队列/steer”外部行为；不复制闭源代码；架构结论以 OpenClaude/官方文档交叉验证 |
| cline | `9989d14` | 中 | `references/cline/sdk/packages/core/src`、`references/cline/apps/cli/src/session/session.ts` | 核心 SDK（会话/工具/账户/遥测）+ CLI 会话层；流式工具调用与 API 重试 | TypeScript、pnpm workspace、Vitest | 借鉴会话层与 SDK 分离；其状态管理与 UI 耦合较深，不适用于本地 Rust 多客户端内核 |
| codex | `c38deaa` | 极高 | `references/codex/codex-rs/core/src/tasks/{mod,regular,compact,review,admission,lifecycle,worker}.rs`、`session/{turn,context_window,async_compaction,compaction_replacement,world_state}.rs`、`context_manager/*`、`agent/{host,registry,control}` | `Session` 拥有 `TurnContext`；任务类型化（regular/compact/review/user_shell/worker）；显式 `TurnState`/`TurnAdmission`；生命周期 Hook；上下文窗口与异步压缩独立管理；`agent` 主机/准入/调用生命周期 | Rust、Tokio、`CancellationToken`、`codex-protocol`、OTel；单测 + 集成/快照 | 借鉴 task/phase 分类、上下文管理与主循环解耦、取消令牌贯穿、生命周期 Hook 分层；不照搬其庞大协议与多 crate 结构 |
| crush | `815e019` | 中 | `references/crush/internal/backend/agent.go`（`dispatchRun`/`beginRun`/`runAgent`/`CancelClientRuns`）、`internal/session/session.go`、`internal/hooks/runner.go` | 后端 `Workspace` 单活 run 协调、客户端 run 取消、Hook runner | Go、Bubble Tea；Go test | 借鉴 run 级取消与后端/UI 分离；不引入其 Go 结构 |
| deepseek-harness | `e018ed8b` | 极高（工程实践） | `.agents/notes/archived/feature/2026-07-16-harness-level-loop.zh.md`、`.../simplification/2026-07-24-agent-loop-observable-state-machine.zh.md`、`packages/{session,goal,subagent,team,compaction,context,skill,mcp}` | 明确区分“轮次/步骤 loop”与“目标式执行策略（Goal/Ralph）”；正交状态维度（生命周期/活动状态/Inbox/轮次结算）；受限扩展边界（pre-step、request、request-error、turn-stopping+steer）；拒绝推测性通用 Loop 服务 | TypeScript monorepo、Cordis 插件、逐文件覆盖率、无密钥快照 | 直接借鉴：目标续跑应作为 loop 之上的策略而非写进 loop 内核；消息投递/steer 与 turn 结算分离；事件边界要少而归属明确；不照搬其 Cordis 插件体系 |
| gemini-cli | `6506765` | 中 | `references/gemini-cli/packages/core/src/core/geminiChat.ts`、`coreToolHookTriggers.ts`、`turn.ts` | `GeminiChat` 维护 turn 历史、`turn` 结构化、工具 Hook 触发 | TypeScript、npm workspace；Vitest | 借鉴 turn 结构化与工具 Hook 触发器；不采用其前端/CLI 绑定的会话模型 |
| goose | `bdaead1` | 低（用户降权） | `references/goose/crates/goose/src/agents/`、`crates/goose-mcp/` | Rust Agent + Extension/MCP 管理；Agent 循环与扩展调用 | Rust、Tokio、MCP；cargo test | 仅作为“扩展/工具注册”旁证；本轮不作为主参考，不采用其 agent 编排 |
| grok-build | `2bdd1d6` | 高 | `references/grok-build/crates/codegen/xai-grok-agent/src/agent.rs`、`xai-grok-sampler/src/doom_loop.rs`、`plugins/hooks_adapter.rs` | 不可变 `Agent`（definition + prompt context + `ToolBridge` + reminder/compaction policy）；采样侧 doom-loop 检测；Hook 适配器 | Rust workspace；cargo test | 借鉴“构建后不可变 Agent 配置 + 每会话策略对象（ compaction/reminder）+ 循环检测”；不引入其商业采样器 |
| minimax-code | `83d6ef8` | 高 | `references/minimax-code/packages/agent-core/src/pi-turn-runner/{pi-turn-runner,turn,hooks,llm-retry,llm-preemption,llm-reply-loop-guard,ptc-tool-executor}.ts` | 以 pi turn-runner 为核：`turn.ts` 编排、Hook、LLM 重试/抢占、回复循环守卫、PTC 工具执行器、媒体降级 | TypeScript、pnpm；bun/vitest | 借鉴 turn runner 的职责拆分（重试、抢占、循环守卫、媒体/工具执行独立文件）与事件桥；不照搬其客户端协议 |
| openclaude | `02223d9` | 极高（Claude Code 行为代理） | `references/openclaude/src/query.ts`、`src/QueryEngine.ts`、`src/Tool.ts`、`src/services/tools/{StreamingToolExecutor,toolOrchestration}.js`、`src/query/*` | `query.ts` 单查询循环整合：模型流、并发/流式工具执行、自动压缩/微压缩、Stop Hook、预算续跑、Provider fallback、工具失败循环守卫、消息队列 | TypeScript、Bun、Anthropic SDK；大量单测/集成 | 借鉴“单入口 query 循环 + 显式依赖（QueryDeps）+ 终止/继续转移 + 独立恢复/压缩/工具执行守卫”；不复制代码；不照搬其 TS 运行时 |
| opencode | `b12e47f1` | 极高 | `references/opencode/packages/core/src/session/context.ts`、`session/runner/{index,step,model,retry}.ts`、`session/{inbox,compaction,model-request,instructions,prompt}.ts`、`tool.ts`、`plugin/hooks.ts` | `SessionContext` 两阶段 `select`/`load`；`SessionRunner.drain` 的 `Position::{Fresh,Continue,BetweenTurns}` 与 `inbox.reach` 边界；`SessionStep.attempt` 统一流/工具 fiber/取消/快照/事件/恢复；工具前后 Hook | TypeScript、Effect、Bun；单测/快照 | 直接借鉴：上下文选择与加载分离、Inbox 边界规则（step 边界只收 steer）、step 级统一恢复/快照/事件；不引入 Effect 运行时 |
| openhands | `d013c64` | 中 | `references/openhands/src/`（Web 前端/服务层）、`openhands/`（后端会话/运行时） | 前后端分离的会话服务、Agent 配置与运行时；工具/沙箱执行在服务端 | TypeScript + Python、React/Vite；vitest/pytest | 借鉴服务端会话与客户端解耦；其编排主要在 Python 服务端，不直接用于 Rust Core 设计 |
| pi | `a6f957f` | 高 | `references/pi/packages/agent/src/{agent-loop,agent,types,stream-fn}.ts` | `runLoop` 双层循环：外层等待 queued follow-up，内层处理 tool calls + steering；`prepareNextTurnContext`（压缩可长跑时轮询 steer）；turn_start/turn_end 事件；并行/串行工具执行 | TypeScript、Bun；单测 | 借鉴“steering 在准备阶段与工具后边界可被拾取”“工具调用后 turn 事件”；不照搬其单包 TS 实现 |
| qwen-code | `b41dd701` | 中 | `references/qwen-code/packages/core/src/core/`、`agents/` | 与 gemini-cli 同源的会话/工具/子代理体系，含 Arena 多代理 | TypeScript；vitest | 借鉴多代理/竞技场组织；不采用其分叉自 gemini-cli 的旧结构 |
| rig | `96958b7` | 极高 | `references/rig/crates/rig-agent/src/agent/{engine,runner,hook,mod}.rs`、`rig-core/src/tool/footprint.rs` | sans-IO `AgentRun` + `engine.rs` 驱动；`AgentHook`/`HookStack` typed 组合；`RunOrigin`/`Settlement`；`ToolCatalog` 快照固定；`Touches::must_wait` 资源脚印并发控制 | Rust、Tokio、futures、WASM 兼容；单测/集成 | 借鉴：状态机与驱动分离、Hook 注册顺序聚合、工具目录按 turn 快照固定、资源冲突判定并发；不复制源码、不引入其完整 provider 栈 |
| system-prompts-leaks | `b805324` | 非 Agent 实现 | `references/system-prompts-leaks/`（多厂商系统提示词语料） | 仅提示词/工具说明语料 | Markdown/文本 | 已检查；不提供循环/编排实现，不适用于本主题架构对比 |

### 2.1 横向结论

1. 成熟 Agent 都把 **“单轮/单步循环内核”** 与 **“外层策略”**（目标续跑、调度、团队、持久队列）分开（Codex `tasks/`、DeepSeek Harness Goal/Ralph 笔记、OpenCode `SessionRunner.drain` 的 `Position`、OpenClaude `query` 外层）。
2. 都有 **显式 turn/step 状态或阶段枚举**，且取消/重试/压缩/恢复/快照/事件在 step 或 turn 边界统一处理，而不是散落在每个功能内部。
3. 扩展点都收敛在少量稳定边界（OpenCode `SessionContext` 两阶段、Codex task/lifecycle、OpenClaude QueryDeps 注入、DeepSeek Harness 四个状态机事件），不把每个私有步骤暴露成永久契约。
4. 持久消息队列/steer 都是 **按边界投递**（OpenCode `reach`、Pi 双层循环轮询 steer、OpenClaude message queue），并优先于自治续跑（用户输入优先）。
5. 子代理/团队/定时任务复用同一套 loop/工具/权限/上下文能力，而不是另起简化循环（Codex task 复用 `TurnContext`、OpenCode subagent 复用 session/step）。

## 3. 网络检索记录

检索日期：2026-12-31（Asia/Shanghai）。`web_search` 工具不可用（内置搜索服务未配置），改用 `curl.exe` 直接抓取官方文档/论文页面并记录 HTTP 状态与字节数；抓取文件保存在临时目录 `%TEMP%/oc-research-20261231-agentloop/`。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | 外部框架 Turn/Middleware 编排 | https://doc.agentscope.io/tutorial/task_hook.html（HTTP 200，50,657 B） | 官网当前文档（2026-12-31 抓取） | AgentScope 提供 `pre/post_reply`、`pre/post_print`、`pre/post_observe`、`pre/post_reasoning`、`pre/post_acting` Hook，基于元类支持继承 | 确认 Hook 边界应覆盖完整生命周期，但不必为每个内部步骤新增事件 |
| 2026-12-31 | 外部框架 Middleware 模型 | https://doc.agentscope.io/tutorial/task_middleware.html（HTTP 200，71,585 B） | 同上 | Middleware 为 onion model，当前主要用于 Toolkit 工具执行：前置处理、拦截改写响应、后置处理、跳过工具 | 确认“中间件”适合工具执行洋葱模型，但不该硬套到所有 Turn 阶段（避免过度抽象） |
| 2026-12-31 | 图状态/持久化/断点恢复 | https://docs.langchain.com/oss/python/langgraph/persistence（HTTP 200，288,070 B） | 官网当前文档 | Persistence/Checkpointer、threads、interrupt、time travel、durability modes | 对照我们的 RunSnapshot/Checkpoint/Inbox 恢复；验证“状态持久化 + 可从检查点继续”的方向 |
| 2026-12-31 | 类型化 Agent 循环与 Hook | https://ai.pydantic.dev/agent/（HTTP 200，463,710 B） | 官网当前文档 | Agents/Dependencies/Hooks/Capabilities/Retries/Timeouts/多代理模式 | 验证 Hooks + 能力组合是主流抽象；不引入其运行时 |
| 2026-12-31 | Runner 生命周期与边界 | https://openai.github.io/openai-agents-python/running_agents/（HTTP 200，275,005 B） | 官网当前文档 | Runner lifecycle/config、agent loop、`max_turns` 与 `MaxTurnsExceeded`、sessions、guardrails、handoffs、tracing、tool execution/approval/error behavior | 对照 Turn 预算/上限与工具错误策略；确认必须有显式 max-turn 语义（已有 `AgentRun` 预算） |
| 2026-12-31 | 工作流挂起/恢复 | https://mastra.ai/docs/workflows/suspend-and-resume（HTTP 200，116,587 B） | 官网当前文档 | 工作流可在 step 挂起、快照、人工介入后恢复 | 对照 Question/审批/Inbox 的挂起与恢复语义 |
| 2026-12-31 | 候选框架覆盖 | https://learn.microsoft.com/en-us/semantic-kernel/frameworks/agent/agent-orchestration/（200，42,234 B）、https://microsoft.github.io/autogen/stable/user-guide/agentchat-user-guide/index.html（200，32,567 B）、https://learn.microsoft.com/en-us/agent-framework/user-guide/workflows/overview（200，48,128 B）、https://docs.crewai.com/en/concepts/crews（200，568,376 B）、https://docs.llamaindex.ai/en/stable/module_guides/workflow/（200，328,054 B）、https://docs.haystack.deepset.ai/docs/agents（200，53,448 B） | 官网当前文档 | 这些框架主要提供多 Agent/图/工作流级编排（orchestration/workflow/crew），与单 Agent turn kernel 的直接对应度低于前五个 | 记录为候选池已检查但非主对比对象（权重相同，非强制排除）；仅吸收“工作流/多 Agent 与单循环分层”思想 |
| 2026-12-31 | 理论基础：ReAct | https://arxiv.org/abs/2210.03629 | Yao et al., 2022（ICLR 2023） | 推理与行动交替进行（reasoning traces ↔ actions ↔ observations） | 映射 `AgentRun` 的 `CallModel` ↔ `CallTools` 循环；不规定持久化/钩子 |
| 2026-12-31 | 理论基础：CoALA | https://arxiv.org/abs/2309.02427 | Sumers et al., 2023 | 语言智能体的认知架构：记忆模块（工作/情景/语义/程序性）、动作空间（内部/外部）、决策循环 | 映射工作记忆→Turn 上下文、MemoryStore、Skills/Tools、Plan/Execute；强调记忆/动作是正交维度 |
| 2026-12-31 | 理论基础：Reflexion | https://arxiv.org/abs/2303.11366 | Shinn et al., 2023 | 语言反馈式自我反思，改进后续尝试 | 映射 Stop Hook 反馈续跑与恢复重试；必须配置上限避免无限循环 |
| 2026-12-31 | 工程实践：工作流 vs Agent | https://www.anthropic.com/research/building-effective-agents | Anthropic, 2024 | 区分 predefined code paths 的 workflow 与自主决策的 agent；给出 prompt chaining、routing、parallelization、orchestrator-workers、evaluator-optimizer 等组合模式 | 支撑“确定性 Turn 阶段流水线 + 模型自主工具循环”的分层；避免把所有逻辑塞进模型或过度自研编排框架 |

### 3.1 外部 Agent 框架对比

候选池逐项记录（顺序不代表权重）：rig-core（已本地精读 `references/rig`，并在 §2 表格中作为高相关参考）、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack。全部已在本轮做官网/源码级检查，未发现可直接替换本项目 Turn 内核的 Rust 组件（rig 为独立 Agent 框架，但其状态机/驱动模式已被吸收，且规则禁止复制源码/引入 Bevy ECS）。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | 官网 2026-12-31 | Agent 基类 + 元类 pre/post Hook（reply/print/observe/reasoning/acting）；Toolkit middleware onion model | Python | Hook 覆盖完整生命周期、支持继承，工具中间件模型清晰 | Python 运行时；middleware 仅覆盖 Toolkit；无法直接嵌入 Rust Core | 借鉴 Hook 生命周期分区与工具洋葱模型；不引入依赖 |
| LangGraph | 官网 2026-12-31 | 图状态机 + Checkpointer + interrupt + time travel + durability | Python/TS | 持久化、断点恢复、人工介入、时间旅行成熟 | 图抽象偏重多节点工作流；与现有 `AgentRun` 状态机/端口体系重复 | 借鉴检查点/恢复语义；不替换现有 `AgentRun` |
| PydanticAI | 官网 2026-12-31 | 类型化 Agent + Dependencies + Hooks + Capabilities + retries/timeouts | Python | 类型安全、能力组合、Hook/重试内建 | Python；无 Rust 对应 | 借鉴能力组合/Hook 设计；不引入运行时 |
| OpenAI Agents SDK | 官网 2026-12-31 | Runner lifecycle + agent loop + sessions + guardrails + handoffs + tracing + tool approval/error 配置 | Python | RunConfig 集中化、max_turns/guardrails/tracing 完整 | 面向 OpenAI 生态；Python | 对照 RunConfig 与 loop 上限/错误策略；不引入依赖 |
| Mastra | 官网 2026-12-31 | Workflow step + suspend/resume + snapshots + human-in-the-loop | TypeScript | 挂起/恢复与快照模型清晰 | TS 生态、偏工作流 | 对照 Question/审批/Inbox 挂起恢复；不引入 |
| Semantic Kernel / AutoGen / Microsoft Agent Framework / CrewAI / LlamaIndex / Haystack | 官网 2026-12-31 | 多 Agent 编排、群聊、流程/图、任务委派、RAG 管线 | 各自生态 | 多 Agent/工作流模式丰富 | 与单 Agent turn kernel 直接对应度低；语言/运行时不同 | 仅作为外层多 Agent 策略旁证；本主题不引入 |
| rig-core（本地 `references/rig`） | `96958b7` | sans-IO `AgentRun` + driver engine + `AgentHook`/`HookStack` + `ToolCatalog` 快照 + `Touches` 并发脚印 | Rust | 与 OpenCreative 最接近（Rust、sans-IO、Ports & Adapters） | 规则禁止复制源码；其 provider/agent 栈与现有端口重叠 | 作为首选设计谱系：状态机/驱动分离、Hook 组合顺序、工具快照/资源冲突 |

## 4. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct: Synergizing Reasoning and Acting in Language Models（arXiv:2210.03629） | Yao et al., 2022 | 推理轨迹与外部行动交替，观测回灌驱动下一步 | `AgentRun` 的 `CallModel` ↔ `CallTools` ↔ `Ready` 循环；工具结果追加后进入下一次模型调用 | 论文不涉及多租户/持久化/审批/钩子；不能据此把全部编排塞进 prompt |
| Cognitive Architectures for Language Agents（arXiv:2309.02427） | Sumers et al., 2023 | 语言智能体 = 记忆模块 + 动作空间 + 决策循环；记忆与动作正交 | Turn 上下文（工作记忆）、`MemoryStore`/`MemoryRetriever`、Skills/Tools、Plan/Goal 分层；持久化与上下文分开 | 概念框架，不含具体并发/事务实现；需按本地边界裁剪 |
| Reflexion: Language Agents with Verbal Reinforcement Learning（arXiv:2303.11366） | Shinn et al., 2023 | 用语言反馈对失败尝试进行反思并改进后续尝试 | Stop Hook 反馈续跑、错误恢复决策（`RecoveryPolicy`）、结构化反馈消息 | 需要严格上限（`stop_hook_block_cap`、恢复次数）与取消语义，否则无限循环 |
| Building Effective Agents（Anthropic 工程报告，2024） | Anthropic | 区分 workflow（预定义代码路径）与 agent（模型自主控制）；推崇简单、可组合模式 | 保持确定性 Turn 阶段（准备/启动/模型/工具/收尾）为代码路径，只把决策交给模型；不引入过度通用编排引擎 | 面向通用产品建议，不提供 Rust 并发/持久化细节；需结合 `AgentRun` 预算 |
| DeepSeek Harness Agent Notes（`.agents/notes/archived/feature/2026-07-16-harness-level-loop.zh.md`、`2026-07-24-agent-loop-observable-state-machine.zh.md`，提交 `e018ed8b`） | DeepSeek（工程实践） | 区分轮次/步骤 loop 与目标式执行策略；状态维度正交；只保留少数扩展边界；避免推测性通用 loop 服务 | 目标续跑保留在 loop 外层；Inbox/Steer 作为独立边界；Hook/扩展不扩张为每步事件 | 其 Cordis/TS 插件实现不适用；仅吸收边界与正交状态原则 |

## 5. 候选开源组件成熟度矩阵

本主题不新增外部依赖，全部复用 workspace 既有依赖与现有端口：

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `tokio`（`sync::watch`/`select!`/`task`） | workspace 固定 | MIT | Rust 异步事实标准，海量生产采用 | 随 workspace 锁定 | 活跃维护；RustSec 跟踪 | 取消、通道、定时、并发 | 完善 | 已在全仓库使用，无新增 | 采用（不新增依赖） |
| `futures`/`futures-util` | workspace 固定 | MIT/Apache-2.0 | 广泛使用 | 锁定 | 活跃 | `join_all`/`buffered` 并发工具批 | 完善 | 已用于 `tool_step` | 采用（不新增依赖） |
| `tracing` | workspace 固定 | MIT | 事实标准 | 锁定 | 活跃 | 结构化日志/诊断 | 完善 | 已用于各模块 | 采用（不新增依赖） |
| `sea-orm` | workspace 固定 | MIT/Apache-2.0 | 活跃 | 锁定 | 活跃 | Inbox pending 查询等既有仓储 | 完善 | 不新增表/查询面，复用 `count_pending` | 采用（不新增迁移） |
| `PolicyPipeline`（自研组合器） | 仓库内 | 项目许可 | 内部 | `431f19b` | 已有单测 | 护栏 + 规则评估聚合 | 有测试 | 需修复重复包裹 | 增强 `ensure_builtin` 幂等 |
| `AgentLoopFactory`（新增组合器） | 仓库内 | 项目许可 | 内部 | 本批新增 | 轻量 | 统一装配、共享 executor、作用域覆盖 | 新增测试 | 仅做编排胶水，无协议/算法自研 | 采用（自研边界最小） |
| rig `AgentHook`/`HookStack` 模式 | `96958b7` | MIT/Apache-2.0 | 高 star | 本地参考 | 活跃 | 设计模式 | 文档完善 | 规则禁止复制源码；仅吸收模式 | 参考不依赖 |

## 6. 方案对比与推荐

### 6.1 备选方案

1. **方案 A（推荐）：统一组合根 + 幂等策略管道 + 统一 HookScope + 显式 Turn 阶段/遥测 + Goal/Inbox 公平性**
   - 新增 `AgentLoopFactory`（位于 `driver/`）统一持有 `LoopRuntime`、仓储、Provider、策略、审批、设置、Hooks 与默认工具/执行器；所有生产构造路径（普通 turn、注入 turn、子代理、团队成员、Cron、后台通知、问题恢复续跑）改用同一工厂；默认 loop 复用同一 `ToolExecutor`，作用域 loop（子代理/团队成员）复用同一 `build_executor` 逻辑与 `PolicyPipeline::ensure_builtin`。
   - 统一 `HookScope::for_session(...)`：所有 Hook 事件从会话/Provider/turn/模型构造完整作用域；`HookRegistry.active_sessions` 保存首个完整 scope 用于 `SessionEnd`。
   - 将 `run_turn_internal`/`run_single_turn`/`execute_turn`/`run_loop` 收拢为显式 Turn 阶段（Prepare/Start/Loop/Finish），增加 `turn.stage.duration_ms` 直方图（`stage` 属性）与阶段 span；保持 `AgentRun` 纯状态机不变。
   - Goal 自动续跑前检查 `session_inbox.count_pending`，有待处理用户消息时让出控制权，交由 Inbox dispatcher 处理。
   - 不新增外部依赖，不改协议/Schema/默认工具 schema/提示词顺序。
2. **方案 B：最小修复**
   - 只修 `PolicyPipeline` 重复包裹与 `HookScope` 字段缺失，不改装配与阶段。代价低但无法消除 8 处构造差异、没有阶段观测、Goal 饥饿仍在。
3. **方案 C：通用 Turn 中间件/插件框架**
   - 为每个阶段定义泛型 `TurnMiddleware` 链、注册表与配置化顺序，模仿 Web 框架/AgentScope onion。灵活但会引入第二套编排抽象，与现有 Hook 总线/端口重叠，违反 DeepSeek Harness 的“少边界、非推测性通用 loop”经验，且高概率破坏事件顺序与 cassette 回放。

### 6.2 推荐方案

- **推荐：方案 A**。
- 理由：直接针对审计出的 6 类“散装”根因；复用既有端口、`LoopRuntime`、`HookRegistry`、`ToolExecutor` 与 seaorm 仓储，不新增依赖；既修真实缺陷（策略双包裹、HookScope 缺失、Goal 饥饿），又提升可观测与统一性；改动可拆为 4 个独立可验收提交。
- 默认选择/配置：不新增配置项；阶段遥测指标名/属性为常量；`AgentLoopFactory` 不是新 trait，不破坏端口方向。
- 放弃其他方案的原因：B 治标不治本；C 过度设计、与现有 Hook 体系冲突、回放风险高。
- 自研边界：只自研组合根胶水（`AgentLoopFactory`）与 `HookScope` 构造辅助；策略评估、护栏、执行器、Hook 注册表、仓储、并发/取消全部复用现有端口与成熟 crate。

## 7. 自我否定批评（冻结前必过）

1. **“这是不是又造了一个 god object？”**
   - 是主要风险。`AgentLoopFactory` 若不断吸收新职责会变成第二个 `StateMachineAgentLoop`。缓解：只持有构造 loop 所需的不可变依赖；不承载 turn 状态、不执行流程；`TurnPipeline` 只做阶段排序与遥测，不复制 `AgentRun` 状态机。若后续需要更多行为，应加端口/策略而非继续膨胀工厂。
2. **“统一执行器会不会改变行为/破坏 cassette？”**
   - `with_runtime` 现在每次新建 executor 且双层包裹 policy；改为共享默认 executor 后，默认 turn 的 policy 评估次数从 N 变为 1（语义等价但计数/开销更小）。需要测试确认护栏仍生效、审批/结果治理/事件顺序不变；`evals/cassettes` 的请求只依赖消息/工具/提示词，不依赖 executor 实例，风险可控但必须跑 `eval_command`。
3. **“HookScope 补全会不会让原本不触发的监听器突然触发，破坏现有测试？”**
   - 这正是预期修复；现有测试主要按事件类型断言，不按 mode/model 过滤。需新增测试固定“Stop/SessionStart/UserPromptSubmit 等事件 scope 含 mode/model/provider”，并跑全量 Hook 测试。
4. **“Goal 续跑让出给 Inbox 会不会导致目标永远不续跑？”**
   - 只有 pending 用户消息存在时让出；Inbox dispatcher 处理后，`run_turn_internal` 会再次进入 goal 记账/续跑。若用户持续排队，目标让位于人类输入是正确语义。但若 Inbox 未被 dispatcher 驱动（嵌入式调用），目标会停在原地等待下一次 turn，这符合“不静默自治”原则，需文档说明并测试。
5. **“更简单的替代？”**
   - 方案 B（仅修双包裹 + scope）更小，但没有解决构造路径不一致与阶段不可观测；可以作为 A 的前两个提交，而不是最终方案。
6. **“是否重复造轮子/过度抽象？”**
   - 未引入新 crate，未实现通用中间件/调度/重试框架；工厂与阶段计时都是薄胶水。真正的基础设施（Tokio、Tracing、SeaORM、既有 Provider/Hook/Executor 端口）全部复用。
7. **“失败路径是否覆盖？”**
   - 工厂在无默认 executor/作用域覆盖时必须显式失败或回退构建，不允许静默使用错误工具表；HookScope 缺失字段不能静默；Goal/Inbox 查询失败时记录告警并停止自治续跑（fail closed，不忽略用户消息）；取消/超时路径保持原语义。
8. **“平台/并发/恢复风险？”**
   - 不新增锁、不跨 `.await` 持锁；`OnceLock` 仅存不可变 executor 指针；HookScope 为值对象；Inbox 查询走现有仓储；快照/恢复格式不变。
9. **“是否遗漏调用点？”**
   - 必须替换所有 8 处生产构造路径与 `AgentBuildContext`/runtime 结构；测试辅助仍可用 `AgentLoopDeps`，但要验证其与工厂行为一致。
10. **“是否把某项目做法误当成本项目应做？”**
    - 未照搬 OpenCode Effect、Codex 多 crate、AgentScope Python 元类、DeepSeek Cordis；只吸收“阶段边界清晰、状态正交、用户输入优先、少扩展边界”的共性，并受本项目 Rust/Ports & Adapters/持久化/安全约束裁剪。

## 8. 用户确认

- 确认方式：尝试调用 `message_user__request_user_input` 提供 A/B/C 选项。
- 工具结果：工具返回 `request_user_input is unavailable in Default mode`（当前会话为 Default 模式，无 Plan 模式的选项式提问工具）。
- 确认结果：按 `AGENTS.md` 第 9 节与项目 Skill 规则“无法使用选项工具时记录原因并按推荐方案实施”，采用 **方案 A**；用户可在验收时要求调整/回退任意提交。
- 关联 ADR/RFC：`docs/adr/0043-agentloop-orchestration.md`。

## 9. 实现边界、风险与不采纳项

### 9.1 目标

- 引入 `AgentLoopFactory`（`driver/factory.rs`），作为组合根唯一 loop 构造入口；`Harness` 持有 `Arc<AgentLoopFactory>`；`from_harness` 与所有注入 turn/子代理/团队/Cron/后台续跑统一走工厂。
- `PolicyPipeline::ensure_builtin` 与 `PolicyEvaluator::guardrails_applied`（默认 false）消除重复包裹；`build_executor` 收敛为单一实现。
- `HookScope::for_session` 统一完整 scope；`HookRegistry` 记住会话首个完整 scope 用于 `SessionEnd`；所有事件分发点接入。
- Turn 阶段显式化与阶段遥测；`LoopState` 仍为 turn 内运行时状态，`AgentRun` 仍为纯状态机。
- Goal 续跑让位于 pending Inbox。

### 9.2 非目标

- 不新增通用 TurnMiddleware 框架、不做配置化阶段顺序、不做插件式 loop 图。
- 不改变 `oc-protocol` 协议/事件/工具 schema，不新增配置项/数据库迁移。
- 不实现新的 Agent 能力（如多模态、持久 PTY、MCP OAuth、microVM 等）；这些属于既有“尚待后续阶段”清单。
- 不复制任何参考项目源码。

### 9.3 失败/取消/恢复/并发/安全风险

- 工厂初始化竞态：`OnceLock` 只写一次；未安装默认执行器时 `build_default` 按需构建并缓存，行为确定。
- 解锁顺序：不新增跨 `.await` 锁；`active_sessions` 仍为短临界区。
- 取消：Turn 阶段计时在取消/失败路径同样结束并上报；不吞掉 `HarnessError::Cancelled`。
- 恢复：不修改快照/事件格式；Goal 让出 Inbox 不丢失目标状态（目标仍 active）。
- 安全：策略护栏必须保持恰好一次；HookScope 仅包含非敏感元数据（会话/模式/模型/Provider/协议/路径）。

### 9.4 不采纳项

- 不引入 LangChain/LangGraph/PydanticAI/AgentScope 运行时。
- 不引入 `tower`/中间件框架或自研泛型 stage trait 注册表。
- 不将阶段顺序配置化（错误配置会导致安全/恢复语义不可预测）。

## 10. 验收与回归计划

### 10.1 验收标准

1. 所有生产 `StateMachineAgentLoop` 构造点改用 `AgentLoopFactory`；`rg "with_runtime\\("` 仅剩 `driver/assembly.rs`/测试辅助；`from_harness` 复用 `harness.executor`。
2. `PolicyPipeline::ensure_builtin` 对已包裹管道不再二次包裹，且护栏仍生效；普通 turn 与注入 turn 使用同一执行器实例（测试验证）。
3. 所有 Hook 事件（含 Stop/Interrupt/StopFailure/SessionStart/SessionEnd/UserPromptSubmit/Subagent/Broadcast/Notification/Compact）作用域含会话 mode/profile/model/provider/protocol（当上下文可用时）；新增测试固定。
4. Turn 阶段指标 `turn.stage.duration_ms` 在成功/取消/失败路径均上报一次 `prepare/start/loop/finish`；`turn`/`model` 既有指标不回归。
5. 存在 pending Inbox 时 Goal 自动续跑不启动下一轮；无 pending 时行为保持（现有 Goal 续跑测试通过）。
6. 不新增配置/迁移/协议变更；`cargo xtask check` 全绿（含 `evals` 回放测试）。

### 10.2 测试层级与失败路径

- 单元：`src/testing/` 新增 `PolicyPipeline::ensure_builtin` 幂等/护栏仍生效测试；`HookScope::for_session` 字段完整性；`HookRegistry::end_active_sessions` 复用完整 scope。
- 集成：`tests/hook_event_wiring.rs` 或新增 `tests/hook_scope_unification.rs` 固定 Stop/SessionStart/UserPromptSubmit scope 的 mode/model/provider；`tests/goal_continuation.rs` 增加 Inbox pending 让出用例；现有 `harness_flow`/`subagent*`/`team*`/`cron*`/`background*` 回归。
- 失败路径：Inbox 查询失败时停止续跑；取消时阶段遥测仍结束；策略评估失败/拒绝保持原语义；工厂作用域 loop 使用作用域工具表。

### 10.3 可观测指标与回滚

- 指标：`turn.stage.duration_ms`（属性 `stage`），可由 `InMemoryTelemetry` 快照断言；OTel 侧经现有 mapping 输出（无需改 OTel 映射，未知指标使用默认直方图命名）。
- 回滚：按提交粒度回退；不改 schema/协议，回退风险局限于编排层。
