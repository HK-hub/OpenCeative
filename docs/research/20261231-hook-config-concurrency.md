# 调研与决策：Hook 事件总线补齐、配置化与工具参数级并发安全

- 日期：2026-12-31
- 关联需求/ADR/RFC/设计：`docs/design/harness/32-hook事件总线与工具并发安全.md`、ADR-0041；并行工具调度原设计见 `docs/design/harness/05-工具与执行系统.md`；Hook 初版见 `docs/research/20261228-hooks.md` 与 ADR-0013/0025。
- 关联规则：`AGENTS.md` 第 9、10、16 节、`docs/rules/reference-research.md`、`docs/standards/research.md`；项目 Skill `technical-selection-research`。
- 调研结论：沿用 `e2eeb1a` 已落地的 26 个 `HookEvent` 事件总线与 `EventListener` 同步/异步/后台监听器模型，不新增与现有生命周期重复的 `Step`/`ToolInit` 事件；补齐 4 个 Hook 标量配置键与种子、修正 `hooks.commands` 数组解析、把 `SessionEnd` 真正接入 Core/CLI 关闭流程；在 `Tool` trait 增加参数感知的 `concurrency_safe(&Value)`，调度策略改为接收 `&dyn Tool + &Value`，为 `run_command` 增加保守只读命令分类（只读分类只影响并发调度，不替代策略/审批/沙箱）。

## 1. 问题与约束

- 要解决的问题：
  1. `HooksSettings` 中 `listener_timeout_ms`/`listener_failure_mode`/`max_context_chars`/`stop_feedback_max_chars` 仅存在代码默认值，未进入数据库配置中心，用户无法通过 CLI/GUI/Agent Settings 调整；`hooks.commands` 解析仍按整个 `HooksSettings` 反序列化，与“数组配置”契约不一致。
  2. `HookEvent::SessionEnd` 与 `HookRegistry::end_active_sessions` 已实现但未接入 `CoreService`/CLI 关闭流程，服务器退出不会触发会话结束 Hook。
  3. 工具并发判定只看静态 `read_only && !mutating`，`run_command` 永远独占；无法表达“同一个工具在部分参数下并发安全”（如 `grep`/`cat`/`tail`），也无法让自定义工具声明参数级并发安全性。
  4. 需要重新评估 Hook 事件粒度，避免遗漏用户关心的 `toolInit`/`step`/`turn` 等语义，也避免为追求事件数量制造重复通知。
- 约束与不变量：
  - `oc-core` 是唯一组合根；Hook/工具调度继续依赖端口与策略，不引入全局单例。
  - 所有可调参数进入配置中心 `config_definitions/config_values/config_history`，启动与热重载都经过 `HooksSettings::validate()`。
  - 开发期 0.x 不保留旧字段/旧结构兼容；`hooks.commands` 直接解析 `Vec<HookCommandConfig>`，不保留对象包装或旧事件名兼容分支。
  - 工具并发安全判定是纯函数、无 IO、失败即保守返回 `false`；不得绕过策略、审批、执行环境与 Sandbox。
  - `PROTOCOL_VERSION` 保持 `0.1.0`；本轮不改变公共协议 DTO 与 TypeScript/Schema 生成物。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号通过 `git -C references/<project> rev-parse --short=10 HEAD` 核对。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d37` | 高 | `mods/types/claude-code.d.ts`（`HookInput`/`HookEventMetadata`/`RegisteredToolSpec`/`PostToolBatchHookInput`）；`examples/hooks/` | 广覆盖 Hook 事件、每工具 `PostToolUse` 可并行而 `PostToolBatch` 每批一次；工具可声明 `isConcurrencySafe?: true`；Hook 支持 async/timeout/updatedInput/到多类 payload | 公开类型与示例，无完整工具执行源码 | **借鉴**：事件命名、PostToolUse 与 PostToolBatch 分层、async Hook、Result 合并；**不采用**：仅在静态 ToolSpec 上声明并发安全（无法表达 `run_command` 参数级差异），也不引入 Claude 专有 Hook 扩展全集 |
| openclaude | `02223d95c6` | 高 | `src/Tool.ts:515-517,871-881`；`src/tools/BashTool/BashTool.tsx:596-603`；`src/tools/BashTool/readOnlyValidation.ts`；`src/services/tools/toolOrchestration.ts:84-120`；`src/utils/hooks/AsyncHookRegistry.ts`；`docs/hook-chains.md` | 工具接口 `isConcurrencySafe(input)`/`isReadOnly(input)` 默认 fail-closed `false`；`BashTool.isConcurrencySafe` 委托 `isReadOnly`，通过命令 allowlist + 危险 flag/操作符校验；连续只读调用聚批并发，写调用独占；Hook 支持同步/异步注册与超时、pre/post/停止反馈/改写输入输出 | TypeScript/Bun；大量 Hook 与 Bash 安全单测 | **采用**：参数级并发安全、连续只读聚批、保守解析失败即不安全、Hook 同步/异步分离；**不采用**：直接移植其大型 shell-quote 安全规则与树解析器（本产品当前无需完整 shell AST，先以更保守的简单命令 allowlist 实现） |
| codex | `c38deaad74` | 高 | `codex-rs/tools/src/tool_executor.rs:135-137`；`codex-rs/core/src/tools/parallel.rs:220-240,338-390`；`codex-rs/core/src/tools/handlers/mcp.rs:195-206`；`codex-rs/protocol/src/hooks.rs`；`codex-rs/hooks/src/lib.rs` | 工具静态 `supports_parallel_tool_calls()` 默认 `false`；`ToolCallRuntime` 用读写锁：并行调用持读锁、独占调用持写锁，保证独占不与任何调用重叠；MCP 读取 `read_only_hint` 或 server opt-in；Hook 14 类事件、命令/异步/超时配置 | Rust workspace；parallel/execpolicy/hooks 测试 | **采用**：默认 fail-closed、读写互斥的调度语义、Hook 配置字段（timeout/async/输出上限）思路；**不采用**：仅静态 `supports_parallel_tool_calls()`（不满足 Bash 参数级判断），也不要求 MCP server 二次 opt-in（本项目已有策略/审批兜底） |
| crush | `815e0190c7` | 高 | `internal/hooks/events.go`、`internal/hooks/runner.go`、`internal/hooks/hooked_tool.go`；`docs/integrations/hooks/index.md` | 13 类 Hook 事件；Hook 并行执行但按配置顺序聚合；Pre 可 allow/deny/halt/改写输入/注入上下文，Post 可改写输出/反馈；默认 opt-in 命令 Hook | Go；Hook 文档与单测 | **采用**：并行执行+配置顺序确定性聚合、Pre/Post 改写语义、失败策略；**不借鉴**：shell 脚本即执行体的默认形态（本项目坚持 argv 与显式 env 白名单） |
| gemini-cli | `65067659da` | 高 | `docs/hooks/writing-hooks.md`；`evals/concurrency-safety.eval.ts`；`integration-tests/hooks-agent-flow.test.ts` | 命令 Hook 以 stdin JSON/stdout JSON/exit 2 为控制协议；强调 stderr 日志、stdout 仅最终 JSON；并发安全评测脚本 | TypeScript/Node；Hook 集成测试与评测 | **借鉴**：退出码与结构化决策双通道、并发安全评测思路；**不采用**：具体事件集合 |
| opencode | `b12e47f12d` | 高 | `packages/core/src/plugin/hooks.ts`；`packages/core/src/tool.ts:259-300`；`packages/core/src/session/system-prompt.ts` | 按领域（session/permission/shell/tool/aisdk/push）注册 Hook；只有 `tool.execute.before` 可失败拒绝，`after` 观察；系统提示要求独立工具并发调用；Effect 管理作用域与释放 | TypeScript/Effect；插件与工具测试 | **借鉴**：领域化事件分区、pre 可拒绝/post 观察、作用域释放与并发调用提示；**不采用**：Effect 运行时作为 Core 依赖 |
| grok-build | `2bdd1d6a63` | 中高 | `crates/common/xai-tool-protocol/src/turn_hook.rs`；`crates/codegen/xai-hooks-plugins-types/src/lib.rs`（既有引用）；`crates/codegen/xai-grok-hooks/src/runner/mod.rs` | turn 生命周期自定义 Hook（before/after_turn）以 fire-and-forget 发送；Stop/StopFailure/StopCancelled 分类；事件 traits/gate | Rust；协议 serde 往返测试 | **借鉴**：turn 终止分类与轻量 payload；**不采用**：fire-and-forget 作为需要阻断/改写的 Hook 语义，不采用其事件 DSL |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime/src/hooks/engine/{hook-registry.ts,types.ts}`；`docs/hooks.md`；`docs/plugins/host-bindings.md` | Hook 引擎、同步命令 Hook 支持 `systemMessage` 展示与额外上下文；事件覆盖 SessionStart/UserPromptSubmit/PreToolUse/PermissionRequest/PostToolUse/Subagent*/PostCompact/Stop；SessionEnd 为 best-effort | TypeScript；Hook 文档与运行时测试 | **借鉴**：同步命令 Hook、systemMessage 与模型上下文分离、SessionEnd best-effort 明示；**不采用**：TUI 展示细节 |
| qwen-code | `b41dd7011d` | 高 | `docs/plans/hook-execution-records-e2e.zh-CN.md` | Hook 执行记录区分成功/exit-2/错误/超时/取消/异步派发；并行 Hook 只计实际开始；turn/prompt 身份归属；异步交接记录为 dispatched | TypeScript/Vitest；E2E 计划 | **借鉴**：Hook 结果状态区分、取消与超时分离、异步派发不阻塞；本轮实现以 metrics/log/Result 状态覆盖，不新增持久 Hook 执行记录表（列入后续） |
| pi | `a6f957f279` | 中 | `packages/agent/src/agent-loop.ts:683-870`；`packages/agent/src/types.ts:269-455`；`packages/coding-agent/src/core/tools/bash.ts` | `beforeToolCall`/`afterToolCall` Hook 围绕工具调用；`runToolCall` 统一走校验/Hook/权限；扩展可拦截 tool_call/tool_result | TypeScript；AgentLoop 测试 | **借鉴**：工具调用统一管线与 before/after Hook；不采用其扩展 API 形态 |
| openhands | `d013c64a6b` | 中 | `openhands/events/`、`openhands/core/`、`openhands/runtime/`（已检索 Hook/并发安全，无直接对应工具级并发声明） | 事件流驱动运行时；工具执行与沙箱在 runtime 层；未发现参数级并发安全 trait | Python；事件与 runtime 测试 | **不采用**：事件流与远程 runtime 过重，且缺少本轮所需参数级并发声明 |
| deepseek-harness | `e018ed8b99` | 高 | `docs/config-catalog.md:127-130`（`maxParallelToolCalls`）；`:2543-2608`（Claude/Codex Hook 适配扩展、hookTimeoutMs、stderr 截断）；`packages/experimental/hooks-*` | 插件化 Hook 适配；最大并行工具数配置；Hook 执行结果事件与超时；工具调用账本/投影 | TypeScript monorepo；插件与配置测试 | **借鉴**：Hook timeout/输出截断、并行上限配置、插件化 adapter；不引入其多包插件系统与 Claude/Codex 兼容层 |
| cline | `9989d14323` | 中高 | `docs/customization/hooks.mdx`（指向 SDK Plugins）；`sdk/examples/hooks/PreToolUse_ModifyInput.ts`、`PreToolUse_BlockDestructive.sh`、`PostToolUse.ts`；`sdk/packages/shared/src/tools/create.ts` | SDK Hook 示例覆盖 PreToolUse 改写输入/阻断破坏性操作与 PostToolUse；工具创建接口，未见参数级并发安全声明 | TypeScript SDK；Hook 示例与 UI 测试 | **借鉴**：PreToolUse 改写/阻断用例；不采用具体 SDK Hook 绑定形态 |
| aider | `5dc9490bb3` | 低 | 检索 `references/aider`（`cmd`、`coders`、`tests`）未发现 Hook 总线或参数级并发安全工具接口 | Python CLI/Coder；LiteLLM/RepoMap | 仅作为编辑/仓库映射参考；已检查排除 |
| goose | `bdaead1654` | 低（用户已降权） | `documentation/docs/guides/context-engineering/hooks.md`、`examples/plugins/hello-hooks/` | Go 插件 hooks；用户已明确不作为主要参考，且非主流 Agent 优先池 | Go/MCP 插件 | 已检查排除；不作为本轮设计依据 |
| rig | `96958b725c` | 高（Rust 架构参考） | `crates/rig-agent/src/agent/hook.rs`（`AgentHook`/`HookStack`/`HookContext`/`OutcomeAction`）；`crates/rig-agent/src/agent/runner.rs:228-262`（`tool_concurrency`/`Touches::must_wait`）；`crates/rig-core/src/tool/footprint.rs`（`Touches::{Reads,Writes,Independent}`、`conflicts_with`） | Hook 以 typed `AgentHook` 组合，支持观察/拦截/改写；工具并发由 `tool_concurrency` 上限与基于读/写脚印的等待图控制；并发结果仍按 call 顺序提交 | Rust；`rig-agent`/`rig-core` 集成与并发测试 | **借鉴**：HookStack 组合与 `Touches` 资源脚印思想；**不采用**：本轮不实现全工具路径脚印解析（需要每工具暴露工作区路径解析，范围与回归成本过大），先把 `Tool::concurrency_safe` + 调度策略端口留作后续 `Touches` 扩展点 |
| system-prompts-leaks | `b805324127` | 非实现参考 | 仓库为系统提示词收集语料 | 无 Agent 运行时、Hook 或并发实现 | Markdown/JSON | 已检查排除；只用于提示词参考，不参与本轮技术选型 |

> 本地 `references/` 全部目录均已逐项核对；`goose` 按用户要求降权，`system-prompts-leaks` 非 Agent 实现，明确排除。

## 3. 网络检索记录

`web_search` 工具在本会话不可用（provider 错误）；按规则改用 `curl.exe` 直接抓取官方文档、GitHub 公开页面、crates.io API 与 arXiv，以下记录均于 2026-12-31 实际执行。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | Claude Code Hooks 官方参考（事件、异步 Hook、updatedInput、PostToolBatch） | `https://code.claude.com/docs/en/hooks`（200，2,809,962 bytes；`dateModified: 2026-12-28`） | 官方在线文档，2026-12-28 | 官方列出 PreToolUse/PostToolUse/PostToolUseFailure/PostToolBatch/PreCompact/PostCompact/SessionStart/SessionEnd、async Hook、updatedInput、PostToolUse 可并行而 PostToolBatch 每批一次 | Hook 事件命名/语义与批次分层 |
| 2026-12-31 | OpenAI Agents SDK Hooks/并发模型 | `https://openai.github.io/openai-agents-python/agents/`、`/running_agents/`、`/tools/`（200） | 在线文档，2026-12-31 抓取 | RunHooks/AgentHooks（on_llm_start/on_tool_start/on_tool_end）、`call_model_input_filter`、工具并发/审批/超时与 max_turns | 生命周期 Hook 组合、模型输入过滤等价物、并发上限配置 |
| 2026-12-31 | PydanticAI Hooks 生命周期 | `https://ai.pydantic.dev/hooks/`（200，260,533 bytes） | 在线文档，2026-12-31 抓取 | before_run/after_run/before_model_request/before_tool_execute/after_tool_execute/on_run_error/wrap_run；Hook 带 timeout；run 级包裹与按阶段派发 | 证明 before/after + wrap/error 模型；本项目用 `Pre/Post/StopFailure` 映射，不引入 wrapper 能力 |
| 2026-12-31 | AgentScope Hooks/Middleware/并发 Agent | `https://doc.agentscope.io/tutorial/task_hook.html`（200）、`task_middleware.html`（200）、`workflow_concurrent_agents.html`（200） | 在线文档，2026-12-31 抓取 | Hooks 覆盖 agent reply/print/observe/reasoning/acting 前后；Middleware 提供 pre/post processing；并发 Agent workflow | 验证 Middleware/Hook 分层与 reason/acting 前后映射到本项目模型步/工具步 |
| 2026-12-31 | crates.io 依赖成熟度（解析/调度/Hook 基础） | `https://crates.io/api/v1/crates/{tokio,futures-util,regex,serde_json,shell-words,shlex,tree-sitter-bash}`（全部 200） | tokio 1.55.1；futures-util 0.3.34；regex 1.13.2；serde_json 1.0.158；shell-words 1.1.1；shlex 2.0.1；tree-sitter-bash 0.25.1（2026-12-31） | workspace 已固定 tokio/futures-util/regex/serde_json；shell-words/shlex 仅作为传递依赖存在；tree-sitter-bash 可用但引入语法解析与维护成本 | 决定不新增依赖：沿用 Tokio/futures-util/regex，不为了简单命令分词新增 shell 解析依赖 |
| 2026-12-31 | ReAct 理论基础 | `https://arxiv.org/abs/2210.03629`（200） | Yao et al., 2022 | 推理与行动交替，工具结果驱动下一步 | 解释 turn/step/model/tool/batch 事件分层；不把每个内部阶段都变成重复 Hook |
| 2026-12-31 | Reflexion 反馈闭环 | `https://arxiv.org/abs/2303.11366`（200） | Shinn et al., 2023 | 语言反馈与重试可改进后续决策 | Stop Hook 反馈续跑与 Hook 结果可观察性的理论依据 |
| 2026-12-31 | CoALA 认知架构 | `https://arxiv.org/abs/2309.02427`（200） | Sumers et al., 2023 | 工作记忆、情景/语义/程序记忆与行动空间分层 | Context/Prompt/Hook 分层与上下文就绪事件 |
| 2026-12-31 | AgentScope 论文 | `https://arxiv.org/abs/2402.14034`（200） | 2024 | 多 Agent 平台与消息/工作流抽象 | 外部框架对 Hook/Middleware 与并发工作流的对照 |
| 2026-12-31 | CWE-78 OS Command Injection | `https://cwe.mitre.org/data/definitions/78.html`（200） | CWE-78，MITRE | 不可信输入拼接 shell 命令会导致命令注入；解析差异是重要风险 | 决定 `command` 模式只接受无引号/无变量/无操作符的简单只读命令；未知语法 fail-closed |

> 检索说明：GitHub raw / 部分 HTML 首页在本次网络环境下返回 000（连接失败），因此本地源码证据以 `references/` 只读快照为准；外部框架证据使用可访问的官方文档站点（Claude、PydanticAI、OpenAI Agents SDK、AgentScope）。未抓取到的 AutoGen/LangGraph 页面仅记录为“候选但无有效文本证据”，未用于关键结论。

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| Claude Code | 官方文档 2026-12-28；本地 `ff48a07d37` | 宽事件 Hook + async/timeout/updatedInput/PostToolBatch；工具静态 `isConcurrencySafe` | 闭源运行时；公开类型与示例 | 事件命名与并发批次语义成熟；Hook 副作用协议清晰 | 静态并发声明无法表达 Bash 参数差异；闭源细节不可核 | 高：直接对齐事件命名、异步与批次；并发需吸收 OpenClaude 的参数级扩展 |
| OpenClaude | `02223d95c6` | `Tool.isConcurrencySafe(input)`/`isReadOnly(input)` 参数级；连续只读聚批、写独占；Bash 安全 allowlist + 解析失败保守；同步/异步 Hook | TypeScript/Zod/shell-quote/tree-sitter（其生态） | 参数级并发与安全分析最完整 | 移植 shell 解析器会引入大依赖与跨平台差异 | 高：采用参数级 trait 与保守 allowlist；不移植其全部解析栈 |
| OpenAI Agents SDK | 在线文档 2026-12-31 | RunHooks/AgentHooks、tool start/end、工具审批/并发/超时、模型输入过滤 | Python；官方 SDK | 生命周期覆盖完整，概念清晰 | 偏 Python SDK；并发主要靠工具并发上限/审批，不是参数级安全分类 | 中高：借鉴 Hook 分层与并发上限配置 |
| PydanticAI | 在线文档 2026-12-31 | before/after run/model/tool、wrap_run、on_run_error、Hook 超时 | Python；官方文档 | 阶段命名与错误/包裹语义完整 | wrapper 语义会增加执行控制复杂度；本项目当前以事件结果合并为主 | 中高：采用 before/after 与超时；不引入 wrap 语义 |
| AgentScope | 在线文档 2026-12-31；论文 2024 | Hooks on reply/observe/reasoning/acting；Middleware pre/post；并发 Agent workflow | Python；文档/框架 | 明确区分 reasoning/acting 前后与 middleware | 事件模型偏 Python 框架抽象；无工具参数级并发分类证据 | 中高：验证模型步/工具步事件分层；不照搬 Middleware 包结构 |
| rig-core | 本地 `96958b725c` | `AgentHook`/`HookStack`；`tool_concurrency` + `Touches::must_wait` 资源脚印 | Rust workspace | Rust 类型化 Hook 组合与资源冲突调度最先进 | `Touches` 需要每工具路径解析与归一化，本轮全量改造风险大 | 高：借鉴 HookStack 与脚印扩展点；本轮采用 `concurrency_safe` 布尔最小可用接口，不实现全量 footprint |
| LangGraph / AutoGen | 外部页面抓取失败（000/内容过少） | 仅保留候选地位 | — | — | 无有效本次证据，不能用模型记忆替代 | 本轮不采用；记录为候选池已检查 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理与行动交替，工具反馈进入下一轮决策 | 事件总线以 ModelResolved/PreModelRequest/PostModelRequest/PreToolUse/PostToolUse/PostToolBatch 覆盖 ReAct 步骤；不新增重复 StepStart/End | 论文不规定工程事件协议，不能据此强行拆出过多 Hook |
| Reflexion（arXiv:2303.11366） | Shinn et al., 2023 | 语言反馈与重试可改进后续行为 | Stop Hook 反馈续跑、ModelRequestFailed/PostToolBatch 可观察反馈 | 需要可靠反馈/评估信号；不能把 Hook 阻断当万能重试策略 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作记忆、长期记忆与行动空间分层 | PromptAssemble/ContextReady/Compact 事件覆盖上下文装配与记忆/技能注入；Hook 上下文按 turn 持久化 | 非工程实现规范，不规定事件命名与并发策略 |
| AgentScope（arXiv:2402.14034） | 2024 | 多 Agent 平台的消息与工作流抽象 | 对照 reasoning/acting 前后与并发 workflow，验证 Model/Tool 事件分层 | 多 Agent 框架抽象，不直接给出 Rust 工具并发 trait |
| CWE-78 | MITRE | 不可信数据进入 shell 可导致命令注入 | `command` 模式拒绝 shell 操作符/变量/引号/通配符，仅允许简单空格分词只读命令；`program` 模式优先 | 不等同于 OS 沙箱；策略/审批/沙箱仍是安全主边界 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `tokio`（已用） | workspace `=1.54.1`（crates.io 最新 1.55.1） | MIT | 1.43B+ 下载；Rust 异步事实标准 | 2026-12-27 | 活跃、广泛审计 | 异步任务/超时/同步原语 | 完整 | 已在用 | **继续复用**：Hook 超时/后台任务、命令执行 |
| `futures-util`（已用） | workspace `=0.3.34`（最新 0.3.34） | MIT OR Apache-2.0 | 1.38B+ 下载；Rust 生态标准 | 2026-08-11 | 活跃 | `join_all`/流并发 | 完整 | 已在用 | **继续复用**：阻塞监听器并发聚合 |
| `regex`（已用） | workspace `=1.13.2`（最新 1.13.2） | MIT OR Apache-2.0 | 1.64B+ 下载 | 2026-11-19 | 活跃、安全维护 | Hook matcher 校验 | 完整 | 已在用 | **继续复用** |
| `serde_json`（已用） | workspace `=1.0`（最新 1.0.158） | MIT OR Apache-2.0 | 1.96B+ 下载 | 2026-12-30 | 活跃 | Hook payload/命令 stdin/stdout JSON | 完整 | 已在用 | **继续复用** |
| `shell-words` | 1.1.1（`Cargo.lock` 传递依赖） | MIT/Apache-2.0 | 213M 下载 | 2025-12-10 | 稳定轻量 | 仅按 POSIX shell 分词，不识别/阻止操作符与执行语义 | 有测试 | 已在依赖树中，但只做分词无法满足安全分类 | **不采用**：不能把分词库误当 shell 安全解析器；本轮拒绝复杂 shell 语法 |
| `shlex` | 2.0.1（`Cargo.lock` 传递依赖） | MIT OR Apache-2.0 | 1.39B 下载 | 2026-05-17 | 稳定 | shell 引号/分词；不提供 bash 安全策略 | 有测试 | 同上 | **不采用**：同上 |
| `tree-sitter-bash` | 0.25.1 | MIT | 35M 下载 | 2025-12-02 | 活跃 | 完整 Bash AST，可做命令结构分析 | 完整 | 体积与绑定复杂度高；当前只读 allowlist 无需全 AST | **暂不采用，列为后续**：若未来支持复杂只读管道/脚本分析再评估 |

**复用/自研边界**：Hook 事件总线、超时/并发聚合、配置中心复用现有 Tokio/futures-util/SeaORM 配置系统；工具并发安全分类属于领域策略（不是通用解析器），自研限于：
1. `Tool::concurrency_safe(&Value)` 契约与 `ToolSchedulingPolicy` 调度决策；
2. `run_command` 的保守只读命令 allowlist 与危险 flag 拒绝列表；
3. Hook 配置解析与 SessionEnd 生命周期接线。
不重复实现 shell 解析器、异步运行时、配置存储或 Hook 执行框架；若未来需求扩展到复杂 shell 命令，优先评估 `tree-sitter-bash`/成熟 AST 解析并走 ADR，而不是继续扩展正则。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）**：保留 26 事件总线；补齐 4 个 Hook 标量配置 + seeds + resolver 直接解析 `Vec<HookCommandConfig>`；`CoreService::shutdown_hooks()` 接入 CLI 关闭路径；`Tool` 增加参数级 `concurrency_safe`，`ToolSchedulingPolicy` 改为 `allows_concurrent(&dyn Tool, &Value)`，`run_command` 使用保守只读 allowlist。
2. **方案 B**：Hook 配置继续只靠代码默认值，工具并发改为静态 `supports_parallel_tool_calls()`（Codex 风格）。
   - 收益：改动最小；代价：用户不能配置 Hook 行为，Bash 只读命令永远串行，无法满足本轮明确需求；不采用。
3. **方案 C**：引入完整 shell-quote/tree-sitter Bash AST 与 Rig `Touches` 资源脚印并发引擎。
   - 收益：并发能力最强；代价：新依赖、跨平台解析差异、60+ 工具路径提取与大规模回归，超出本轮剩余任务，且当前策略/审批主边界不变；不采用（列为后续演进）。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 理由：
  - 直接补齐现有实现与配置中心/关闭生命周期的断点；
  - 参数级并发声明遵循 OpenClaude 实证，且 `ToolSchedulingPolicy` 以 `&dyn Tool + &Value` 保留未来接入 Rig `Touches` 的扩展点；
  - `run_command` 采用 fail-closed 的保守简单命令分类，避免把安全边界寄托在 shell 分词器上；
  - 不新增依赖、不改公共协议、不保留旧兼容分支。
- 默认选择/配置：
  - `hooks.max_context_chars=16000`、`hooks.listener_timeout_ms=10000`、`hooks.listener_failure_mode=continue`、`hooks.stop_feedback_max_chars=4000`；
  - `hooks.commands` 默认 `[]`，数组元素支持 `mode=blocking|background`；
  - 工具并发默认沿用 `harness.parallel_tool_calls=true`、`harness.max_parallel_tool_calls=4`；`run_command` 只读命令按 allowlist 并发，其他命令仍独占。
- 放弃其他方案的原因：方案 B 无法满足参数级并发与配置中心要求；方案 C 超出当前边界且引入不必要依赖/回归风险。

## 8. 用户确认

- 确认方式：本会话没有可用的选项式 ask-user-question 工具；用户已在上一轮明确要求“继续前面说明的剩余任务”，并在 `/goal` 中明确要求 Hook 配置化、同步/异步监听器与工具参数级并发判断。按规则记录无法询问原因并采用推荐方案 A；本调研文档与设计/ADR 留痕，若后续用户选择 B/C 再做方案修订。
- 关联 ADR/RFC：`docs/adr/0041-hook-event-bus-and-tool-concurrency.md`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：Hook 配置中心闭环、SessionEnd 退出接线、参数级工具并发安全与 `run_command` 只读分类、完整测试与文档/Skill 同步。
  - 非目标：不新增 `ToolInit`/`StepStart` 重复事件；不实现 `Touches` 全工具路径脚印并发；不实现 Hook 执行记录持久化表；不实现复杂 shell AST 分析；不改协议/schema；不做前端。
- 端口/适配器与模块边界：
  - `EventListener` 保持端口；`HookRegistry` 保持唯一组合；`HooksSettings` 经配置中心解析；`ToolSchedulingPolicy` 保持端口，默认实现组合 `Tool::concurrency_safe`。
- 失败/取消/恢复/并发/安全风险：
  - 配置非法值在启动/热重载解析阶段拒绝，保留上一代设置；
  - 后台监听器失败/超时只记录指标与告警，不阻断主流程；阻塞监听器遵守 failure mode；
  - `run_command` 分类解析失败、存在 shell 操作符/变量/引号/重定向/管道一律独占；分类结果不改变策略/审批/沙箱；
  - `SessionEnd` 为 best-effort，受每个 Hook 超时/关闭预算约束，不阻塞进程无限退出；
  - Hook 事件顺序保持注册顺序聚合、批次后只触发一次 `PostToolBatch`。
- 不采纳项：
  - 不新增 `StepStart`/`ToolInit` 事件（映射到 ModelResolved/PreModelRequest/PostModelRequest/PreToolUse/PostToolUse/PostToolBatch/SessionReady；避免重复触发与破坏 Hook 顺序）。
  - 不把 `shell-words`/`shlex` 当作安全解析器；不引入 `tree-sitter-bash`（本轮）。
  - 不新增旧 `hooks.commands` 对象格式兼容分支；0.x 直接接受数组。

## 10. 验收与回归计划

- 验收标准：
  1. `config_definitions` 中 hooks 分类共 5 条，`hooks.commands` 为 JSON 数组；4 个标量配置默认值与范围正确；运行时配置支持覆盖、非法值拒绝与热重载；
  2. `HookRegistry::end_active_sessions` 与 `CoreService::shutdown_hooks()` 触发 `SessionEnd`，CLI 关闭路径调用 `shutdown_hooks()`；
  3. `Tool::concurrency_safe` 默认 fail-closed 能力判断；`DefaultToolSchedulingPolicy` 按 tool+args 决策；`RunCommandTool` 对 grep/cat/tail 等只读简单命令安全，对 rm/git/管道/变量/重定向/PTY/stdin 等拒绝；
  4. 既有并行工具调度、Hook 生命周期、配置中心、全量测试与 `cargo xtask check` 通过；
  5. 文档、ADR、design README、`docs/standards/agent-verified-components.md` 同步。
- 测试层级与失败路径：
  - 白盒：`src/testing/hooks.rs`（end_active_sessions、配置非法）、`src/testing/tool_scheduling.rs`（默认/覆写策略）；
  - 集成：`tests/hook_config.rs`、`tests/tool_concurrency.rs`、`tests/s20_hooks_lifecycle.rs`/CoreService shutdown 测试；
  - 失败路径：非法配置、未知事件、超时/后台失败、无效 JSON 工具参数、危险命令参数、PTY/stdin 并发拒绝、SessionEnd 多次/空会话。
- 可观测指标与回滚方案：
  - 继续使用 `hook.*` 审计计数、`hook.listener.timeout`、`hook.background.completed/timeout`；工具调度保持日志与既有 telemetry；
  - 配置非法时保留上一代 Snapshot；回滚只需恢复配置值；代码回滚按提交粒度执行。
