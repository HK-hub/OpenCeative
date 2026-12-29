# 调研与决策：s20 综合 Agent Turn（四阶段 Hook 生命周期、每步 Turn Packet 与 Stop 续跑）

- 日期：2026-12-29
- 关联需求/设计：Harness 20 项清单 s20 Comprehensive Agent Turn（All Mechanisms, One Loop）；`docs/design/harness/03-AgentLoop与运行时.md`、`docs/design/harness/05-工具与执行系统.md`、`docs/design/harness/07-策略审批与安全.md`、`docs/design/harness/09-扩展协议MCP与ACP.md`、`docs/design/harness/12-重构路线图与验收门槛.md`、`docs/design/harness/14-配置中心与执行环境.md`；`docs/research/20261228-hooks.md`、`docs/research/20261229-background-task-delivery.md`
- 关联规则：`AGENTS.md` 第 2、3、7、9、10、11、14 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已按方案 A 实施完成，真实本地模型综合 E2E 与全量确定性测试通过，用户已验收（2026-12-29）**（选项工具结果见 §8，实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. **四阶段 Hook 生命周期与共享注册表**：在既有 `PreToolUse`/`PostToolUse` 基础上补齐 `UserPromptSubmit`（提交 prompt 前，可 `Block` 或 `Inject` 附加上下文）与 `Stop`（本轮即将结束，可观察，也可 `Block`/`Inject` 要求带反馈续跑）；`HookContext` 改为类型化 `HookPayload`（Tool/UserPrompt/Stop），`HookRegistry` 改为内部共享可变注册表（`Arc<RwLock<Vec<Arc<dyn Hook>>>>`），由 `Harness` 唯一创建并注入普通 turn、后台/定时/子代理/团队唤醒 turn，消除每个 loop 各自新建注册表导致的接线割裂。
  2. **每模型步 Turn Packet 重装配**：`StateMachineAgentLoop` 不再只在 turn 开始时渲染一次系统提示词；每个模型步重新组合基础系统提示词、UserPromptSubmit 注入上下文、记忆/技能片段、压缩摘要、对话消息（含后台/定时/团队/子代理注入通知）与动态工具池（含 MCP 工具刷新），并让压缩策略、精确 token 计数与最终请求使用同一份装配快照。
  3. **Stop 反馈续跑（有上限）**：模型无工具调用进入结束时触发 Stop Hook；`Block`/`Inject` 产生 `<stop-hook-feedback>` harness 注入消息并开启新一轮模型调用，后续 Stop Hook 收到 `stop_hook_active=true`；每个 turn 的续跑次数由 `harness.stop_hook_block_cap`（integer，默认 8，1..=100，参考 Qwen Code `DEFAULT_STOP_HOOK_BLOCK_CAP=8`/`MAX=100`）限制，耗尽后忽略阻断并正常完成 turn。`oc-agent` 增加纯状态机迁移 `continue_after_stop_hook()`，仍受模型调用次数预算约束。
  4. **综合 E2E 验收**：新增单 turn 综合集成测试，把 UserPromptSubmit 注入、记忆/技能装配、策略/审批、Pre/Post 工具 Hook、工具结果、通知消息注入、动态 MCP 工具进入下一轮、Stop 反馈续跑、事件/消息/快照持久化串在同一个 `StateMachineAgentLoop` 中验证；另补 UserPromptSubmit 阻断、Stop 上限、取消/失败观察与共享 Hook 注入 turn 测试。
  5. **范围控制**：本方案不新增依赖、不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）、内置工具保持 47；新增 1 条配置（`harness.stop_hook_block_cap`，配置总数 111 → 112）。教学版 `compact` 工具不作为本批必选：当前已具备模型请求前自动压缩、溢出恢复压缩与 `session.compact` RPC；若引入模型可调用 `compact` 工具需同时把 run 预算/墙钟贯通到压缩调用，留作方案 B 选项。

## 1. 问题与约束

- 问题：s01–s19 各机制分别落地后，s20 要求把它们放回同一个可运行循环并验证真实协同，而不是继续增加孤立组件。逐项检查当前代码发现 4 个缺口：
  1. Hook 只覆盖 `PreToolUse`/`PostToolUse`，缺少 s20 明确列出的 `UserPromptSubmit` 与 `Stop`；且 `Harness` 执行器、`StateMachineAgentLoop::new`、后台通知、Cron、子代理通知、Team 投递各自构造 `HookRegistry`，在 `Harness` 上注册的 Hook 无法作用到注入 turn。
  2. 系统提示词在 `run_loop` 开始时渲染一次，后续模型步只刷新消息/记忆/技能/工具；UserPromptSubmit 注入上下文与每步动态状态没有统一快照入口，压缩策略与最终请求也存在重复组装。
  3. Stop 阶段没有任何 Hook 或反馈续跑机制；Claude Code/Codex/Qwen Code/Pi/AgentScope 均支持“模型想停时由 harness 检查并要求继续”（验证、清理、审计、修复循环）。
  4. 缺少把全部机制串在同一个 turn 的综合集成测试；现有测试按域分散，无法证明“机制很多，循环一个”。
- 目标：在不破坏既有端口边界与状态机纯度的前提下，补齐四阶段 Hook、共享注册表、每步 Turn Packet 重装配与 Stop 有界续跑，并以综合 E2E 测试验证所有机制在同一循环中的实际装配效果。
- 非目标：命令型/HTTP 型 shell Hook（需要受控子进程、超时与执行环境）；SessionStart/SessionEnd/PreCompact/PostCompact/SubagentStop 等扩展事件全集；模型可调用 `compact` 工具；max_tokens 截断升级与 continuation；MCP server 状态文本段；Steering/Follow-up 队列；新协议字段或新 EventKind。
- 不可违反的不变量：
  1. `oc-agent` 保持纯状态机、无 IO、可序列化；Stop 续跑只能通过显式纯迁移实现，不能把 Hook 或消息 IO 放进 `oc-agent`。
  2. Hook 是进程内同步旁路端口，不做阻塞 IO；策略仍负责 allow/ask/deny，审批仍负责人工确认，Hook 不替代策略/审批。
  3. transcript 是唯一事实源：UserPromptSubmit 阻断时不得持久化用户消息、不得开启 turn；Stop 反馈必须写入 `messages`（`MessageRole::User`，带 harness 注入声明与截断），模型下一轮通过正常上下文加载看到；禁止把 Hook 反馈伪装成真实用户输入。
  4. 所有模型调用（含 Stop 续跑）必须继续受 `AgentRun` 模型步数预算、`BudgetManager` 与墙钟约束，禁止无界循环。
  5. 开发阶段不做内部兼容：`HookContext` 字段、`StateMachineAgentLoop::new` 依赖结构、旧 HookRegistry 构造方式同步替换全部调用方；仅保留对外协议/外部标准兼容。
  6. 不新增通用依赖；复用现有 `tokio::sync::{RwLock, watch}`、SeaORM 配置中心、`AgentRun` 状态机与现有消息/事件仓储。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29；`references/` 只读，全部项目均检查并记录（按用户此前要求，`goose` 保留记录但不作为采用来源；`system-prompts-leaks` 仅作提示词语料）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低 | `aider/coders/base_coder.py`、`aider/main.py` | 单进程 REPL/命令循环，请求前临时拼装消息；无独立生命周期 Hook 或 Stop 反馈协议 | Python，无 Rust 侧可复用组件 | **不采用**：无 s20 所需的 Hook/Turn Packet/停止握手，作为基线排除 |
| claude-code | `ff48a07d3757` | 直接相关（语义/类型） | `mods/types/claude-code.d.ts`（`HookInput` 联合含 `UserPromptSubmit`/`PreToolUse`/`PostToolUse`/`Stop`/`StopFailure`/`PreCompact`/`PostCompact`/`SubagentStop`，`hookSpecificOutput` 含 `UserPromptSubmit.additionalContext`/`suppressOriginalPrompt`）；`CHANGELOG.md:219,2024,9968`（Stop 阻断上限 `CLAUDE_CODE_STOP_HOOK_BLOCK_CAP`、`additionalContext` 可继续 turn）；`references/system-prompts-leaks/Anthropic/claude-code/claude-code-haiku-4.5.md:16`（`<user-prompt-submit-hook>` 反馈视为用户指令） | Hook 事件 + 同步/异步返回；UserPromptSubmit 可阻断/追加 context；Stop 可阻断并要求继续，`stop_hook_active` 防递归 | TypeScript 类型定义、变更日志、提示词快照；无法直接依赖 | **采用**：四阶段事件命名、UserPromptSubmit 阻断/上下文、Stop 反馈续跑与上限思想；**不采用**：完整事件全集、shell/HTTP Hook、权限更新协议（留后续） |
| cline | `9989d14323e8` | 相关 | `sdk/packages/shared/src/hooks/events.ts`（`agent_start`/`prompt_submit`/`tool_call`/`tool_result`/`pre_compact`/`agent_end`）；`sdk/packages/shared/src/hooks/contracts.ts`（`HookControl{cancel,context,systemPrompt,appendMessages,replaceMessages}`） | 类型化事件负载 + `HookControl` 上下文/消息改写 | TypeScript + Zod；单测覆盖 hooks | **采用**：类型化 payload、prompt_submit 上下文注入；**不采用**：`replaceMessages` 直接改历史、命令型 Hook |
| codex | `c38deaad7415` | 直接相关（Rust 实现） | `codex-rs/hooks/src/schema.rs:103-131`（`PreToolUse`/`PostToolUse`/`PreCompact`/`SessionStart`/`UserPromptSubmit`/`SubagentStop`/`Stop`）；`hooks/src/events/user_prompt_submit.rs`（`should_stop`/`stop_reason`/`additional_contexts`）；`hooks/src/events/stop.rs`（`StopOutcome{should_stop,should_block,block_reason,continuation_fragments}`）；`core/src/session/turn.rs:1060-1100,1323-1365`（Stop 阻断后记录 hook prompt、`stop_hook_active=true`、`continue`）；`core/src/hook_runtime.rs` | 事件 Outcome 值对象；Stop 续跑通过 `stop_hook_active` 与 continuation fragment 注入消息；Hook 运行时与核心 loop 解耦 | Rust；`codex-hooks` crate 单测/快照 schema；配置分层信任模型 | **采用**：Stop `should_block` + `stop_hook_active` + 反馈消息续跑；UserPromptSubmit 阻断/上下文；**不采用**：命令行 Hook 进程、插件信任/沙箱体系、PreCompact 等全事件 |
| crush | `815e0190c71d` | 相关 | `internal/hooks/events.go`（`PreToolUse`/`PostToolUse`/`PostToolUseFailure`/`PermissionRequest`/`PermissionResult`/`SessionStart`/`SessionEnd`/`TurnStart`/`TurnEnd`/`StopFailure`/`Interrupt`/`PreCompact`/`PostCompact`）；`internal/hooks/input.go`（Claude 兼容 payload，`LastAssistantMessage`） | Hook 事件枚举 + 兼容 Claude payload；TurnEnd/StopFailure 观察 | Go；hooks 包有测试 | **采用**：生命周期事件划分与 `last_assistant_message` 字段；**不采用**：命令 Hook 管道与 Go 运行时 |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `packages/core/agent/src/runtime-types.ts:312-330,476-488`（`inject(message)` 注入上下文、`agent/turn-stopping` 生命周期事件）；`packages/core/agent/src/index.ts`（agent loop/inbox）；`packages/core/session/src/known-event-types.ts:44-45`（`hook/invoked`/`hook/result`）；`packages/core/agent/src/dispatch.ts`（fire-and-forget 通知不 veto 生命周期） | 事件驱动 agent runtime、通知与主流程隔离、durable inbox | TypeScript/Cordis；大量单测 | **采用**：Turn 前注入上下文与 turn-stopping 观察语义；**不采用**：Cordis/事件投影框架、复杂持久通知 outbox（已有消息表） |
| gemini-cli | `65067659da4d` | 相关 | `packages/core/src/hooks/types.ts:43-55`（`BeforeTool`/`AfterTool`/`BeforeAgent`/`AfterAgent`/`BeforeModel`/`AfterModel`/`BeforeToolSelection`/`PreCompress`/`Notification`/`SessionStart`/`SessionEnd`）及 `DefaultHookOutput`/`BeforeModelHookOutput` 等 | 11 类 Hook 事件 + 输出子类按事件特化 | TypeScript；hookAggregator 单测 | **采用**：事件特化输出/上下文改写思想；**不采用**：11+ 事件全集与模型请求改写（超出本批） |
| goose | `bdaead165409` | 按用户要求降权 | `documentation/docs/guides/context-engineering/hooks.md`、`examples/plugins/hello-hooks/` | Go 插件 hooks 文档与示例 | Go；非主流参考 | **不采用**：用户已明确不作为主要参考；未发现不可替代机制 |
| grok-build | `2bdd1d6a6369` | 直接相关（Rust） | `crates/codegen/xai-hooks-plugins-types/src/lib.rs:76-116`（`UserPromptSubmit`/`Stop`/`StopFailure`/`StopCancelled`/`PreToolUse`/`PostToolUse`/`PermissionDenied`/`Notification`/`SubagentStart`/`SubagentStop`/`PreCompact`/`PostCompact`）；`crates/codegen/xai-grok-hooks/src/runner/mod.rs:397-455`（`StopHookOutcome{additional_context}`）；`crates/codegen/xai-grok-shell/src/session/acp_session_impl/turn_end_hooks.rs`（StopFailure/StopCancelled 分类报告） | Hook 事件 DSL + `EventTraits`（gate/matcher）+ Stop/Failure/Cancel 三类结束事件 | Rust；schema/集成测试 | **采用**：Stop 结果分类（完成/失败/取消）与 `additional_context`；**不采用**：命令 Hook 分发与 workspace RPC 转发 |
| minimax-code | `83d6ef829e74` | 相关 | `packages/agent-modules/plugin-hooks/src/contracts.ts:2-14`（`PLUGIN_HOOK_EVENTS` 含 `UserPromptSubmit`/`Stop`/`PreCompact`/`PostCompact`/`SessionStart`/`SessionEnd`/`SubagentStart`/`SubagentStop`）；`packages/local-runtime/src/hooks/engine/types.ts`（Pre/Post ToolUse 输入输出） | 统一事件列表 + Claude/Codex 兼容格式 | TypeScript；plugin-hooks 单测 | **采用**：事件集合与兼容命名；**不采用**：插件包权限/命令 Hook 基础设施 |
| openclaude | `02223d95c6c8` | 直接相关（最完整 TS 实现） | `src/types/hooks.ts:58-150`（同步 Hook 响应 schema：`UserPromptSubmit.additionalContext`、`PreToolUse` 权限/`updatedInput`、`PostToolUse`、`Stop`）；`src/utils/hooks.ts:3885-3960,4096-4125`（`executeStopHooks`/`executeUserPromptSubmitHooks`）；`src/utils/hooks.ts:2105,2147`（`Stop hook feedback:`/`UserPromptSubmit operation blocked by hook:`） | 多 Hook 结果聚合、Exit Code 2 阻断、Stop 可返回反馈续跑；`stop_hook_active` 传递 | TypeScript/Bun；hooks 大量单测 | **采用**：四阶段 Hook 语义、Stop 反馈消息格式与 `stop_hook_active`；**不采用**：shell Hook 执行/权限更新/Elicitation |
| opencode | `b12e47f12dbd` | 直接相关 | `packages/core/src/plugin/hooks.ts`（仅 `tool.execute.before` 可失败拒绝，`after` 观察）；`packages/core/src/session/{context,hook-message,background-result,inbox}.ts`（按请求装配 `SessionContext{instructions,tools,...}`、Hook 消息投影、`<background-result>` 渲染、SQLite durable inbox） | 请求级上下文快照、Hook 消息类型转换、后台结果/收件箱与主循环解耦 | TypeScript/Effect；SQLite/Drizzle；单测丰富 | **采用**：每请求上下文装配、`pre` 可拒绝/`post` 仅观察；**不采用**：Effect 运行时与插件领域结构 |
| openhands | `d013c64a6b05` | 中（观测模型） | `src/types/agent-server/core/events/hook-execution-event.ts:7-80`（`HookEventType` 含 `PreToolUse`/`PostToolUse`/`UserPromptSubmit`/`SessionStart`/`SessionEnd`/`Stop`；`HookExecutionEvent` 记录工具名、message_id、blocked、reason、exit_code） | Hook 执行事件可观测模型（blocked/reason/stdout） | 当前克隆为前端/事件类型快照，缺 agent loop 源码 | **采用**：Hook 审计字段与事件类型；**不采用**：其实现细节（克隆不完整） |
| pi | `a6f957f279b5` | 直接相关 | `packages/agent/src/types.ts:254-305`（`finishTurn` 可 `continue`/`end`、`prepareRequest` 每请求重置 context/model/thinking、`getFollowUpMessages` 在模型将停时追加消息继续外层循环、`getSteeringMessages`）；`packages/agent/src/agent-loop.ts:184-330`（外层 follow-up 循环） | 双层循环（内层工具/steering、外层 follow-up）；每请求上下文准备；`beforeToolCall` 可 block | TypeScript；`agent-loop.test.ts` | **采用**：每请求上下文准备与“将停时以 follow-up 继续”模型（映射为 Stop 反馈续跑）；**不采用**：steering 队列与完整配置系统 |
| qwen-code | `b41dd7011df8` | 直接相关 | `packages/core/src/hooks/user-prompt-submit.ts`（`UserPromptSubmitDecision{blockReason,additionalContext}`）；`packages/core/src/hooks/stopHookCap.ts`（`DEFAULT_STOP_HOOK_BLOCK_CAP=8`、`MAX_STOP_HOOK_BLOCK_CAP=100`、超限警告）；`packages/core/src/hooks/types.ts:32-70`（事件枚举含 `UserPromptSubmit`/`Stop`/`StopFailure`/`PreCompact`/`PostCompact`） | UserPromptSubmit 决策值对象；Stop 连续阻断上限常量与超限告警 | TypeScript；hooks 单测（stopHookCap、user-prompt-submit 等） | **采用**：UserPromptSubmit 决策结构、Stop 上限默认 8/最大 100、超限处理；**不采用**：命令 Hook/多传输（http/prompt）体系 |
| rig | `96958b725c2c` | 直接相关（Rust） | `crates/rig-agent/src/agent/hook.rs:813-1020`（`AgentHook`：`on_run_start`/`on_model_select`/`on_completion_call`/`on_model_turn_finished`/`on_invalid_tool_call`/`on_dispatch`/`on_outcome`/`on_run_settled`；`HookAction::{Continue,Stop,Apply}`；`HookStack` 顺序组合） | 类型化生命周期 Hook + 洋葱/顺序栈 + 请求/结果改写（Apply）与中止（Stop） | Rust；`rig-agent` + 大量 golden/probe 测试 | **采用**：生命周期点划分、顺序栈、Continue/Stop/改写语义；**不采用**：作为依赖（框架耦合重、异步/Send 约束与 Bevy 生态；本项目保留自有 `Hook` 同步端口） |
| system-prompts-leaks | `b805324127e6` | 语料 | `Anthropic/claude-code/claude-code-haiku-4.5.md:16`（`<user-prompt-submit-hook>` 反馈按用户指令处理）；`Anthropic/claude-code/*` 技能/工具提示词 | 系统提示级 Hook 反馈约定 | 提示词文本语料，非代码 | **采用**：Hook 反馈在提示词中声明来源的写法；不引入语料内容进产品 |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。本地 `references/` 仅作源码证据；以下为本次实际网络检索与核对结果（未使用模型记忆替代）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | s20 验收语义与全流程 | `https://learn.shareai.run/zh/s20/`（HTTP 200） | 页面标题 “s20 Comprehensive Agent Turn — All Mechanisms, One Loop”；内容含 Turn Packet 7 步、四类 hooks（UserPromptSubmit/PreToolUse/PostToolUse/Stop）、LLM 前压缩+reactive compact、cron/background 通知注入、MCP 动态工具池 | 确认 s20 是“综合集成/归位”而非再发明机制；确认四类 hooks 与 Stop 观察要求 | §1 缺口、§7 方案范围、§10 验收 |
| 2026-12-29 | 外部框架最新提交核对 | `git ls-remote <repo> HEAD`：agentscope-ai/agentscope、0xPlaygrounds/rig、langchain-ai/langgraph、openai/openai-agents-python、pydantic/pydantic-ai、mastra-ai/mastra、microsoft/agent-framework、microsoft/semantic-kernel、crewAIInc/crewAI、run-llama/llama_index、deepset-ai/haystack | AgentScope `311c87d9855f`、rig `9c6b251045f5`、LangGraph `b792412387b6`、OpenAI Agents SDK `3507c80d4158`、PydanticAI `d13e8a1892a7`、Mastra `d4e5ca952191`、Agent Framework `0a4e3ab5584a`、Semantic Kernel `f63e0ed87184`、CrewAI `7122963e4f05`、LlamaIndex `84453fa82764`、Haystack `1a48575e134e` | 11 个外部候选均为当前 HEAD；AgentScope/PydanticAI/Mastra 比本地 `target/ext` 快照更新，已 `git fetch --depth 1 origin HEAD` 拉取核对 | §4 外部框架对比（避免旧快照/旧调研替代当次核对） |
| 2026-12-29 | LangChain/LangGraph middleware 能力 | `https://docs.langchain.com/oss/python/langchain/middleware/overview`（HTTP 200） | 文档（对应 LangGraph `b792412387b6`） | Middleware 在每一步控制 agent 执行，支持 Human-in-the-loop interrupt；强调 per-step 控制 | §4 对比：中间件/拦截与 per-step 控制思想 |
| 2026-12-29 | AgentScope agent 能力与生命周期 | `https://docs.agentscope.io/latest/en/building-blocks/agent`（HTTP 200）；最新源码 `311c87d9855f`：`src/agentscope/middleware/_base.py`（`on_reply`/`on_reasoning`/`on_check_permission`/`on_acting`/`on_model_call`/`on_compress_context`/`on_system_prompt`）、`agent/_agent.py`（压缩工具/系统提示变换/steering） | AgentScope 2.x 最新 HEAD `311c87d9855f` | 洋葱式 7 执行点中间件 + system prompt 变换；`on_reply` 吞掉 `ReplyEndEvent` 可强制再来一轮（等价 Stop 续跑）；可用 `on_compress_context` 工具主动压缩 | §4 对比；§7 方案 A 的 Stop 续跑、system prompt per-step 变换、compact 工具参考 |
| 2026-12-29 | PydanticAI capabilities/lifecycle hooks | `https://ai.pydantic.dev/capabilities/overview/`（HTTP 200）；最新源码 `d13e8a1892a7`：`docs/capabilities/overview.md`、`docs/capabilities/compaction.md` | PydanticAI 最新 HEAD `d13e8a1892a7` | Capability 统一打包 tools/instructions/model settings/生命周期 Hook；Hook 可拦截并修改模型请求、工具调用与整体 run；支持 `request_compaction` 模型主动压缩 | §4 对比；§7 方案 B 的 compact 工具与能力打包思想 |
| 2026-12-29 | Mastra processors 每步控制 | `https://mastra.ai/docs/agents/processors`（HTTP 200）；最新源码 `d4e5ca952191`：`packages/core/src/processors/index.ts` | Mastra 最新 HEAD `d4e5ca952191` | `processInputStep()` 在 agentic loop 每一步（含工具续轮）运行，可改模型/tools/配置；processor 可 `abort`/tripwire | §4 对比：每步装配快照 + 中止语义 |
| 2026-12-29 | OpenAI Agents SDK 生命周期 Hook | `https://openai.github.io/openai-agents-python/ref/lifecycle/`（HTTP 200） | SDK 最新 HEAD `3507c80d4158` | `RunHooksBase` 提供 `on_llm_start/end`、`on_agent_start/end`、`on_handoff`、`on_tool_start/end`；以观察回调为主，guardrails 另行阻断 | §4 对比：Hook 点命名与观察/阻断分离 |
| 2026-12-29 | Rust Hook 候选组件成熟度 | `https://crates.io/api/v1/crates/agent-hooks`、`.../agent-control-spec`、`.../rig-core` | `agent-hooks 0.1.0`（MIT，35 下载，2026-03-04）；`agent-control-spec 0.4.0-beta.2`（MIT，164224 下载，2026-11-04）；`rig-core 0.48.0-rc.3`（MIT，5932554 下载） | `agent-hooks` 是 CLI Hook 适配器且采用量极小；`agent-control-spec` 为 beta 外部策略判定运行时；`rig-core` Hook 体系成熟但与完整框架耦合 | §6 组件矩阵：不新增依赖，复用并扩展现有 `Hook` 端口 |
| 2026-12-29 | 理论/论文核验 | `https://export.arxiv.org/api/query?id_list=2210.03629,2405.15793,2303.11366,2303.17651,2407.01502`（HTTP 200） | ReAct `2210.03629v3`（2022-10-06）；SWE-agent `2405.15793v3`（2024-05-06）；Reflexion `2303.11366v4`（2023-03-20）；Self-Refine `2303.17651v2`（2023-03-30）；AI Agents That Matter `2407.01502v1`（2024-07-01） | 观察回灌、ACI、语言反馈迭代、成本/停止权衡均有同行论文依据 | §5 理论映射 |
| 2026-12-29 | Claude Code 官方 Hook 文档 | `https://code.claude.com/docs/en/hooks`、`https://docs.anthropic.com/en/docs/claude-code/hooks`、`https://docs.claude.com/en/docs/claude-code/hooks` | 均 SSL/连接失败（未能取得页面） | 未能直连官方文档；改用本地 `references/claude-code` 类型定义/CHANGELOG、`references/openclaude` 源码、`references/qwen-code` 源码与 `references/system-prompts-leaks` 提示词快照交叉验证，结论一致 | 记录检索失败；不把失败来源当作已核实官方页面 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同，逐项给出选择/排除理由。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `311c87d9855f` | 单 Agent 统一接口 + 7 执行点洋葱 Middleware（`on_reply`/`on_reasoning`/`on_check_permission`/`on_acting`/`on_model_call`/`on_compress_context`/`on_system_prompt`）；`on_reply` 可吞结束事件强制下一轮；Steering/Budget/LongTermMemory 中间件 | Python；自有 Middleware/Event/Message/Model 体系 | 生命周期点完整、每轮 prompt 变换、续跑语义成熟 | Python 运行时；洋葱异步生成器模型重，难以直接移植到 Rust 同步 Hook 端口 | **采用其语义**（per-step system prompt 变换、Stop 续跑、按需压缩）**不引入依赖** |
| rig-core / rig-agent | `9c6b251045f5` | `AgentHook` 类型化生命周期 + `HookStack` 顺序组合 + `HookAction::{Continue,Stop,Apply}`；`on_completion_call` 可改写每次请求、`on_outcome`/`on_run_settled` 收尾；Streaming/Blocking 统一 | Rust；rig-core/rig-agent crates；workspace `Cargo.toml` 版本 0.48.0-rc.3（MIT） | Rust 生态最接近的 Hook 抽象；类型安全、可组合、可从 Hook 停止/改写 | 引入依赖会把整个 rig Agent 类型/异步 trait 体系带入，和本项目 `oc-agent` 纯状态机/自研端口边界冲突；且 core 仍为 rc | **设计参考优先**；不新增依赖，保留自有同步 `Hook` trait + 顺序注册表，吸收 Continue/Block/Inject 语义 |
| LangGraph / LangChain | `b792412387b6`（LangGraph）；文档 2026-12-29 | 图/状态机 + Middleware（每步控制）+ Human-in-the-loop interrupt + durable checkpoint | Python/JS；LangChain 生态 | per-step 控制与人工中断成熟；图编排强 | 图模型与 checkpoint 体系重；与本地单进程 Agent loop/SeaORM 体系重复 | **不采用**：吸收 per-step middleware 与 interrupt 思路；图编排不适用本项目单循环架构 |
| OpenAI Agents SDK | `3507c80d4158` | `RunHooksBase`：`on_llm_start/end`、`on_agent_start/end`、`on_handoff`、`on_tool_start/end`；guardrails 独立阻断；sessions 持久化 | Python；RunHooks/Guardrails/Sessions | 生命周期命名清晰、观察型 Hook 低耦合 | Hook 仅观察，不能阻断/注入（由 guardrails 另做）；不支持 Stop 反馈续跑 | **部分采用**：事件命名/观察与阻断分离；本项目 Hook 需要阻断+注入，故扩展 `HookDecision` |
| PydanticAI | `d13e8a1892a7` | Capabilities 打包 tools/hooks/instructions/model settings；生命周期 Hook 可拦截修改模型请求、工具调用与整体 run；`request_compaction` 按需压缩 | Python；Capability/Agent 装饰器体系 | 能力打包与按需压缩设计先进；生命周期 Hook 覆盖广 | Python 装饰器风格；beta 期 API 演进多；Rust 侧无对应 crate | **采用思想**：Turn 上下文按模型步装配、按需压缩参考（方案 B）；**不引入依赖** |
| Mastra | `d4e5ca952191` | Processor 管线：`processInput()` 起始一次、`processInputStep()` 每个 agentic step（含工具续轮）可改模型/tool choice/上下文；`processOutputStep()`；tripwire `abort` | TypeScript/Effect；`@mastra/core` | 每步装配/改写清晰，显式取消/tripwire | TS 运行时；processor 体系庞大 | **采用**：每模型步重装配 + 显式中止语义；不采用依赖 |
| Microsoft Agent Framework | `0a4e3ab5584a` | Agent hooks 规范 8 个拦截点（`agent_startup`/`input`/`output`/`agent_shutdown`/`pre_model_call`/`post_model_call`/`pre_tool_call`/`post_tool_call`），三态裁决 fail-closed、变换写回、verdict-before-durability | .NET/Python；`agent-framework`；`agent-hooks` 契约 | 拦截点完整、fail-closed 与持久化顺序严谨 | .NET/Python 双栈；外部 `agent-control-spec` 仍 beta；引入成本高 | **采用原则**：Hook 失败/阻断 fail-closed、变换写回；不引入框架 |
| Semantic Kernel | `f63e0ed87184` | Kernel Hooks（phase1/2）+ Filters（FunctionInvocation/AutoFunctionInvocation/PromptRender）分层拦截 | .NET/Python/Java；SK 生态 | 过滤器分层成熟、模板渲染拦截 | 平台生态偏 .NET；与本项目端口/策略体系重叠 | **不采用**：仅借鉴“分层过滤 + 渲染前改写”思想 |
| CrewAI | `7122963e4f05` | before/after kickoff、execution hooks、LLM hooks、tool hooks、step hooks、event listener | Python；Crew/Flow 编排 | Hook 覆盖面广、事件监听完整 | 多 Agent 角色编排框架，非单 Agent harness；无 Rust 复用 | **不采用**：范围不匹配；借鉴执行前/后 Hook 命名 |
| LlamaIndex | `84453fa82764` | Workflows/Agent runner + callbacks/instrumentation；工具/事件回调分散 | Python/TS；LlamaIndex 生态 | 数据/RAG 生态强 | 无统一四阶段 Hook 契约；架构中心是 RAG/Workflow | **排除**：无直接可复用的单循环 Hook 端口；不相关于 s20 核心缺口 |
| Haystack | `1a48575e134e` | Pipeline 组件模型 + 组件级 hook/compaction 组件（如 `CompactionHook`） | Python；Haystack Pipeline | 组件化 pipeline、compaction 组件清晰 | 非 Agent Loop 架构；Hook 粒度在 pipeline/component 而非 turn 生命周期 | **排除**：与 s20 四阶段 Hook/Stop 续跑不匹配 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct: Synergizing Reasoning and Acting in Language Models（arXiv:2210.03629v3） | Yao et al., 2022-10-06 | 交替进行推理与行动，并把观察回灌进下一轮推理 | 工具结果、后台/定时/团队通知、Stop 反馈都以消息/上下文回到下一轮模型请求；Turn Packet 每步重新装配 | 未规定 Hook 生命周期、上下文压缩与权限审批实现 |
| SWE-agent: Agent-Computer Interfaces Enable Automated Software Engineering（arXiv:2405.15793v3） | Yang et al., 2024-05-06 | 好的 Agent-Computer Interface（ACI）决定工具反馈质量与可恢复性 | 工具结果治理/截断、压缩与 Stop 反馈消息都按明确格式标注来源与边界，避免污染模型理解 | 关注 ACI/GUI 设计，不涉及 hook 注册表/状态机迁移 |
| Reflexion: Language Agents with Verbal Reinforcement Learning（arXiv:2303.11366v4） | Shinn et al., 2023-03-20 | 语言反馈可作为跨轮改进信号，提升具身/决策任务表现 | Stop Hook 的阻断反馈形成“完成 → 校验 → 反馈 → 再执行”闭环，对应 `<stop-hook-feedback>` 注入 | 其反思存储在外部记忆，本项目反馈写入 transcript 且受 turn 预算/上限约束 |
| Self-Refine: Iterative Refinement with Self-Feedback（arXiv:2303.17651v2） | Madaan et al., 2023-03-30 | 生成 → 反馈 → 修订可迭代提升输出质量，但需要停止条件 | Stop 续跑提供可编程反馈迭代；`harness.stop_hook_block_cap` 提供硬停止上限防止无限精修 | 假设同模型自反馈，不覆盖外部 Hook 校验；未定义预算/并发 |
| AI Agents That Matter（arXiv:2407.01502v1） | Kapoor et al., 2024-07-01 | Agent 评估需同时关注成本、重试/停止控制与准确性，避免无约束搜索 | Stop 续跑计入模型调用预算；`stop_hook_block_cap` 限制最大续跑；综合 E2E 使用真实本地模型（`#[ignore]` 显式运行）验证装配，Hook 边界用脚本化 Provider 保证确定性 | 偏基准与评测方法，不给出具体 Rust 架构 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| 现有 `Hook` 端口 + `HookRegistry` | 本项目（s04 起） | 项目许可 | 本项目已用于工具 Pre/Post Hook 与测试 | 当前 HEAD `4cac71e` 之后 | 自有同步内存实现，无外部供应链 | 需扩展至 4 事件 + payload 类型 + 共享注册表 | `src/testing/hooks.rs` + 全量测试 | 与 `ToolExecutor`/`StateMachineAgentLoop` 同构，可直接注入 | **复用并扩展** |
| `tokio`（`sync::RwLock`/`watch`） | `=1.54.1`（workspace 锁定） | MIT | crates.io 事实标准，全生态采用 | 现有锁定版本 | 活跃、成熟 | 共享 Hook 注册表并发读写、turn 取消/唤醒 | 现有测试与文档 | 已是 workspace 依赖，无新增 | **复用（无新增依赖）** |
| `rig-agent` / `AgentHook` | `0.48.0-rc.3`（`9c6b251045f5`） | MIT | `rig-core` crates.io 593 万下载，Rust Agent 主流框架 | rc.3；活跃 | 活跃；但框架整体仍 rc | 生命周期 Hook + HookStack + Apply/Stop 非常完整 | golden/probe 测试完整 | 引入会把整套 rig Agent 类型/异步 trait 带入，与本项目纯状态机/端口边界冲突；且禁止复制源码 | **仅设计参考，不引入依赖** |
| `agent-hooks` | `0.1.0` | MIT | 35 下载，采用极少 | 2026-03-04 | 早期项目，维护未知 | CLI Hook 适配器（Claude Code/Cursor/Codex/OpenCode 等），非进程内类型化 Hook 端口 | 文档有限 | 与本项目内存 Hook 端口目标不一致 | **不采用** |
| `agent-control-spec` | `0.4.0-beta.2` | MIT | 16.4 万下载，beta；ResponsibleAI 规范实现 | 2026-11-04 | beta，规范/运行时仍在演进 | 无状态策略判定运行时，实现 `agent-hooks` 拦截契约；适合策略/外部命令 Hook 判定 | 规范文档与测试；未核实生产案例 | 与本项目已有策略/审批引擎重叠；作为未来命令 Hook 适配器候选 | **不采用（留待命令 Hook 阶段评估）** |
| 现有 `AgentRun` 状态机 | `oc-agent`（本项目） | 项目许可 | 已被全部 turn/恢复测试覆盖 | 当前 HEAD | 纯状态机、无 IO、可序列化 | 需新增纯迁移 `continue_after_stop_hook()` | `crates/oc-agent/tests/agent_run.rs` | 最小、可验证、保持纯度 | **扩展** |
| 现有配置中心 / `HarnessSettings` | 本项目（单一 baseline） | 项目许可 | 111 条配置定义、CLI/GUI/SDK 共用 | 当前 HEAD | SeaORM 事务 + history/outbox | 新增 `harness.stop_hook_block_cap` | `tests/runtime_config.rs` 等 | 与既有校验/解析路径一致 | **扩展** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：四阶段 Hook + 共享注册表 + 每步 Turn Packet + Stop 有界续跑 + 综合 E2E**
   - `HookEvent::{UserPromptSubmit, PreToolUse, PostToolUse, Stop}`；类型化 `HookPayload`；`HookDecision::{Continue, Block, Inject}`；`HookRegistry` 共享可变、`Harness.hooks` 唯一实例注入全部 turn（含后台/Cron/子代理/团队唤醒）；`StateMachineAgentLoop::new` 改为 `AgentLoopDeps` 显式依赖集合。
   - UserPromptSubmit：阻断则拒绝 prompt（无消息/无 turn 事件，稳定错误码 `hook_blocked`）；注入上下文进入本轮系统提示词，并在每个模型步可重渲染。
   - Stop：观察完成/取消/失败；完成态 Block/Inject 以 `<stop-hook-feedback>` 注入用户消息并 `continue_after_stop_hook()` 续跑，`stop_hook_active` 防重入，`harness.stop_hook_block_cap` 默认 8、最大 100 防止无限循环。
   - 每模型步 Turn Packet：系统提示词（基础模板 + hook 上下文）、记忆、技能、压缩摘要、消息（含注入通知）、动态工具池在同一 `prepare_model_context` 快照中生成并复用于压缩/计数/请求。
   - 配置 +1（111→112），工具数 47 不变，协议不变，无新依赖。
2. **方案 B：方案 A + 模型可调用 `compact` 工具 + max_tokens continuation + MCP 状态段 + PreCompact/PostCompact Hook**
   - 新增 `SessionCompactor` 端口与 `compact` 工具（47→48），需把 run 预算/墙钟贯通到压缩调用；补齐 `ProviderError` 的 max_tokens 截断升级/续写与 `PreCompact`/`PostCompact` Hook；系统提示词附加已连接 MCP server 摘要。
   - 收益：与教学版 s20 工具表最接近、错误恢复更完整；代价：跨 provider 的 max_tokens/continuation 语义差异大，需单独调研与真实厂商契约测试，本批范围显著膨胀。
3. **方案 C：最小集成验收**
   - 不新增 `UserPromptSubmit`/`Stop` 事件与配置；只共享 `HookRegistry`、补综合 E2E 测试并修复发现的接线缺陷。
   - 收益：改动最小、风险最低；代价：s20 明确要求的四类 hooks 仍缺两类，验证/清理类 Stop Hook 场景无法实现，综合验收不完整。

### 7.2 推荐方案

- 推荐 **方案 A**：直接补齐 s20 与主流 Agent 的核心缺口（四阶段 Hook、共享注册表、每步 Turn Packet、Stop 有界续跑），同时把风险限制在现有端口与状态机内，不引入新依赖/协议变更。
- 默认配置：`harness.stop_hook_block_cap=8`（1..=100，与 Qwen Code `DEFAULT_STOP_HOOK_BLOCK_CAP=8`/`MAX=100` 一致）；`Stop` 反馈消息按 `harness.max_tool_output_chars` 截断；`harness.stop_hook_block_cap` 写入单一 baseline 种子与 `config_history`。
- 放弃 B 的原因：`compact` 工具与 max_tokens continuation 涉及预算语义/provider 差异与真实厂商契约，超出 s20 综合装配核心；`session.compact` RPC + 自动/溢出压缩已覆盖上下文压缩主路径，留作独立调研批次。
- 放弃 C 的原因：无法满足 s20 的四类 Hook 与 Stop 续跑验收，也会让“综合 E2E”退化为重复既有域测试。
- 自研边界：仅扩展领域端口/注册表（`hooks`、状态机迁移、Turn Packet 编排）与配置种子；复用现有 Tokio/SeaORM/消息仓储/上下文组装/压缩；不引入 rig/agent-hooks/agent-control-spec 等外部框架或 beta 组件。

## 8. 用户确认

- 确认方式：2026-12-29 调用选项式 `message_user__request_user_input` 提交 3 个问题（Q1 方案范围 A/B/C；Q2 Stop Hook 语义：可阻断续跑+上限 / 仅观察 / 阻断续跑但不设配置上限；Q3 `compact` 工具是否纳入本批）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项实施——方案 A；Stop Hook 支持 Block/Inject 反馈续跑并新增 `harness.stop_hook_block_cap`（默认 8，1..=100）；本批不新增模型可调用 `compact` 工具（复用 `session.compact` RPC、请求前自动压缩与溢出恢复压缩）。
- 用户补充要求（2026-12-29）：综合 E2E 不使用 MockProvider，直接使用用户提供的本地 OpenAI Responses 端点配置（`http://127.0.0.1:3425/v1`、模型 `group/free-and-prod`、本地测试 key）写入测试配置；实现为 `tests/s20_comprehensive_turn.rs` 的 `#[ignore]` 真实模型测试（支持环境变量覆盖，已显式 `--ignored` 运行通过）。确定性 Hook 边界测试（阻断/注入/上限/失败观察）仍使用脚本化 Provider，以满足 `AGENTS.md` 第 15 节确定性测试要求。
- 关联 ADR：`docs/adr/0013-s20-comprehensive-agent-turn.md`（提议，待用户验收）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - Hook 领域：`harness/hooks/{types,ports,registry}.rs`（4 事件、类型化 `HookPayload`、`HookDecision`、共享 `HookRegistry`、AuditHook 指标）。
  - Loop/Driver：新增 `AgentLoopDeps` 依赖结构；`harness/driver/{assembly,state_machine,loop_runner,turn_lifecycle,context_step,model_step,tool_step,support,types}.rs` 与独立子模块 `driver/stop_hooks.rs`（Stop 反馈格式化/上限，保持单文件 ≤400 行、函数 ≤50 行）；`harness/context/fragments/conversation.rs` 增加工具配对投影稳定化。
  - 状态机：`oc-agent/src/state_machine.rs` 新增纯迁移 `continue_after_stop_hook()`；`crates/oc-agent/tests/agent_run.rs` 补迁移/非法阶段测试。
  - 共享装配：`harness/assembly/{harness,parts,builders,tools}.rs` 构建唯一 `Harness.hooks`；`harness/background/notification.rs`、`harness/cron/{runtime,scheduler/execution}.rs`、`harness/subagent/{runtime,notification,child}.rs`、`harness/team/{runtime,delivery,worker}.rs`、`harness/agent/{ports,core}.rs` 透传 `hooks`；`StateMachineAgentLoop::new` 改为接收 `AgentLoopDeps`，全部调用方（含测试）同步替换。
  - 配置：`harness/settings/{constants,model,error}.rs`、`config_system/{constants,mod}.rs`、`seeds/harness.rs`（26→27 条）、`runtime_config/resolver/base_settings.rs`；配置总数 111→112。
  - 测试：`src/testing/hooks.rs` 扩展；`tests/s20_hooks_lifecycle.rs`（阻断/注入/Stop 上限/失败观察/共享 Hook 注入 turn）；`tests/s20_comprehensive_turn.rs`（真实本地 OpenAI Responses 模型单 turn 综合 E2E，`#[ignore]` + 测试配置默认值/环境变量覆盖）；`tests/context.rs`（工具配对投影）；`tests/runtime_config.rs` 补配置默认/覆盖/校验；`tests/common/harness_support.rs` 增加共享 `StopProbe`；更新既有 `StateMachineAgentLoop::new` 调用方与 `tests/common/{cron,team}_support.rs`。
- 失败/取消/恢复/并发/安全语义：
  1. UserPromptSubmit 阻断：在持久化用户消息与写入 TurnStarted 之前返回 `HarnessError::HookBlocked{event,reason}`，失败码 `hook_blocked`；不产生消息/事件，不影响会话后续使用；`run_turn_internal` 清理预算并结束 span。
  2. UserPromptSubmit 注入：`HookDecision::Inject{context}` 汇总多个 Hook 上下文（带 `[hook名]` 前缀），append 到本轮系统提示词；不写入用户消息，不污染 transcript；每个模型步重渲染，含 Stop 续跑后的模型步。
  3. Stop 正常完成：模型无工具调用 → 评估 Stop Hook（payload 含 outcome=completed、`last_assistant_message`、`stop_hook_active`）；`Continue` 直接完成；`Block{reason}`/`Inject{context}` 在未达上限时 append `<stop-hook-feedback attempt="N">`（`MessageRole::User`、harness 注入声明、截断）→ `AgentRun::continue_after_stop_hook()` → 保存快照 → 下一模型步；后续 Stop Hook 收到 `stop_hook_active=true`。
  4. Stop 上限：达到 `harness.stop_hook_block_cap` 后忽略 Block/Inject，记录 `hook.stop.block_cap_exceeded` 与 warn 日志，按当前最终答复完成；空反馈视为无续跑请求；`AgentRun` 模型步数预算仍独立生效（耗尽则按既有预算失败路径终止）。
  5. Stop 取消/失败：`finish_cancelled`/`finish_failed` 以 outcome=cancelled/failed 调用 Stop Hook（仅观察，不续跑）；UserPromptSubmit 被阻断的失败不触发 Stop Hook。
  6. 并发/注册：`HookRegistry` 用 `Arc<RwLock<Vec<Arc<dyn Hook>>>>`，求值前取快照克隆，不在持锁期间调用 Hook，允许运行期注册且避免重入死锁；Hook 为同步内存回调，禁止阻塞 IO/持有异步锁。
  7. 安全：Hook 反馈与上下文均按 harness 注入文本处理并受 `max_tool_output_chars` 截断；日志/错误不记录 prompt 正文或 Hook 上下文全文（仅事件名、Hook 名、长度/计数）；不改变策略/审批/沙箱边界。
- 不采纳项：方案 B/C；命令/shell Hook；SessionStart/End 等扩展事件；模型可调用 compact 工具；max_tokens continuation；MCP 状态段；steering/follow-up 队列；新协议字段/EventKind。

## 10. 验收与回归计划

- 验收标准：
  1. 四阶段 Hook 端口：`HookEvent` 含 `UserPromptSubmit`/`PreToolUse`/`PostToolUse`/`Stop`；`HookContext` 类型化 payload；`HookDecision::{Continue,Block,Inject}`；`HookRegistry::register(&self)` 共享克隆可见；`AuditHook` 产出 `hook.prompt.submit`/`hook.tool.pre`/`hook.tool.post`/`hook.stop` 计数。
  2. UserPromptSubmit：阻断时返回 `hook_blocked` 错误且会话无新增消息/事件；注入上下文出现在该 turn 每个模型请求的系统提示词中；同名多 Hook 的 Inject 按注册顺序合并，首个 Block 短路并带 `[name]` 前缀。
  3. Stop：完成态 Block/Inject 触发反馈消息与额外模型调用（`stop_hook_active=true`）；达到配置上限后不再续跑并正常完成；取消/失败时 Stop Hook 被调用但仅观察；空反馈不续跑。
  4. 每模型步 Turn Packet：系统提示词每步重新渲染（含 Hook 上下文）；工具定义/记忆/技能/消息每步重新读取；工具执行中途注册的新工具与写入的注入通知在下一模型请求可见；压缩策略/精确计数/最终请求使用同一快照。
  5. 共享 Hook 注册表：`Harness.hooks` 与 `Harness.executor`、`from_harness` turn、后台/Cron/子代理/团队注入 turn 使用同一实例；测试验证在 `Harness.hooks` 注册的 Hook 能观察工具事件与 Stop 事件（至少覆盖普通 turn + 一条注入 turn 路径）。
  6. 综合 E2E（真实本地模型）：单 turn 覆盖 UserPromptSubmit 注入 → 记忆/技能进入上下文 → 模型调用 `s20_bridge` → 工具写入通知并动态注册 `mcp__docs__search` → 下一请求包含通知与动态工具（且工具结果先于通知）→ Stop Hook 首次阻断注入反馈 → 续跑最终完成；断言实际模型请求内容、消息/事件/快照与 Stop hook 事件序列。
  7. 回归与边界：工具总数保持 47、配置总数 112、`PROTOCOL_VERSION` 与 schema 不变；`cargo xtask check` 全量通过；生产文件 ≤400 行、测试文件 ≤500 行、生产函数体 ≤50 行。
- 测试层级与失败路径：
  - 白盒 `src/testing/hooks.rs`：注册表空/阻断短路/Inject 合并/共享克隆/审计计数/上下文构造器访问器。
  - 状态机 `crates/oc-agent/tests/agent_run.rs`：`continue_after_stop_hook` 从 Completed（含已交付 Done）回 Ready、保留 `model_calls`；非 Completed 阶段拒绝。
  - 生命周期 `tests/s20_hooks_lifecycle.rs`：UserPromptSubmit 阻断/注入；Stop Block/Inject 续跑与 `stop_hook_active`；Stop 上限（cap=1/2）；取消/失败观察；共享注册表在注入 turn 生效。
  - 综合 E2E `tests/s20_comprehensive_turn.rs`（`#[ignore]`）：真实本地模型单 turn 全机制（按验收标准 6）；另由 `tests/context.rs` 确定性覆盖工具配对投影。
  - 配置 `tests/runtime_config.rs`：`harness.stop_hook_block_cap` 默认 8、覆盖值、非法范围 0/101 拒绝。
  - 既有回归：更新 `StateMachineAgentLoop::new` 调用方为 `AgentLoopDeps`、`HookContext` 构造与 `tests/common/{cron,team}_support.rs`；全部既有测试保持通过。
- 可观测指标与回滚：新增 telemetry 计数 `turn.blocked`、`hook.stop.continue`、`hook.stop.block_cap_exceeded`；默认不注册新 Hook 时行为与旧版一致（UserPromptSubmit/Stop 立即返回 Continue），可通过配置/移除 Hook 回滚；变更集中在驱动层，不涉及数据库 schema 迁移（仅配置种子新增一行，开发期 baseline 重建）。

## 11. 实施结果与门禁（2026-12-29）

- 已按方案 A 落地：
  1. Hook 领域：`HookEvent` 四阶段、`HookScope`/`HookPayload`（Tool/UserPrompt/Stop）/`StopOutcome`、`HookDecision::{Continue,Block,Inject}`；`HookRegistry` 内部 `Arc<RwLock<Vec<Arc<dyn Hook>>>>`，共享克隆、运行期注册、首个 Block 短路、Inject 合并、不持锁调用；`AuditHook` 覆盖四类事件。
  2. 共享装配：`Harness.hooks` 唯一实例通过 `build_executor`、`AgentLoopDeps`、`StateMachineAgentLoop::from_harness`、`BackgroundRuntime`/`CronRuntime`/`SubagentRuntime`/`TeamRuntime` 与 `AgentBuildContext` 注入全部普通/注入 turn；全部 `StateMachineAgentLoop::new` 调用方替换为 `AgentLoopDeps`。
  3. UserPromptSubmit：`start_turn` 先求值 Hook，Block 返回 `HarnessError::HookBlocked`（失败码 `hook_blocked`，不写消息/事件、不计 `TurnFailed`），Inject 进入 `LoopState.hook_context` 并在每模型步追加到系统提示词。
  4. 每步 Turn Packet：`ModelTurnPacket{projection,tools,system_prompt}` 统一用于 token 估算、精确计数、压缩策略与最终请求；`ConversationFragment` 投影把工具执行期间追加的通知延后到对应 tool_result 之后（transcript 保持 append-only 原顺序）。
  5. Stop 有界续跑：Stop `Block/Inject` 写入 `<stop-hook-feedback attempt=N>`（`MessageRole::User`、harness 注入声明、`max_tool_output_chars` 截断）并调用 `AgentRun::continue_after_stop_hook()` 纯迁移；`stop_hook_active` 传递；`harness.stop_hook_block_cap`（默认 8，1..=100，配置总数 111 → 112）限制续跑；取消/失败仅观察，`HookBlocked` 不触发 Stop。
  6. 内置工具保持 47；无对外协议 DTO/schema 变更，`PROTOCOL_VERSION` 保持 `2026-12-28.1`；无新增依赖。
- 测试与门禁结果：
  - 白盒 `testing::hooks` 8 项、状态机 `oc-agent` 6 项、上下文投影 `tests/context.rs` 2 项、生命周期 `tests/s20_hooks_lifecycle.rs` 6 项、配置 `tests/runtime_config.rs` 7 项均通过；全量 `cargo test --workspace --offline --exclude oc-sandbox-native` 通过，`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过。
  - 真实本地模型综合 E2E：`cargo test -p oc-core --offline --test s20_comprehensive_turn -- --ignored --nocapture` 通过（本地端点 `http://127.0.0.1:3425/v1`、模型 `group/free-and-prod`；实际模型完成 `s20_bridge` 调用、通知注入、动态 `mcp__docs__search` 下一轮可见、Stop 反馈续跑，模型调用 2+ 次）。
  - 规模检查：本轮改动生产 `.rs` 均 ≤400 行、测试 `.rs` 均 ≤500 行、生产函数体均 ≤50 行；`cargo xtask check`（含 `schema --check`、`clippy -D warnings`、全量测试含 `oc-sandbox-native`、doc 构建）与 `git diff --check` 全部通过。
