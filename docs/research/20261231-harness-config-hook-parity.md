# 调研与决策：Harness 配置抽取与 Hook 事件补齐（Wave 2）

- 日期：2026-12-31
- 关联需求/设计：`docs/design/harness/33-Harness配置与Hook事件补齐.md`、`docs/design/harness/32-hook事件总线与工具并发安全.md`、ADR-0042
- 关联规则：`AGENTS.md` 第 9、10、16 节；项目 Skill `technical-selection-research`
- 调研结论：以 Claude Code 2026-12-28 官方 Hook 目录与 OpenClaude/Codex/Crush 的实现为基线，将当前 26 个事件扩展为 37 个并全部接入真实生命周期（新增 PermissionDenied、InstructionsLoaded、FileChanged、Notification、ConfigChange、PreModelSwitch、PostModelSwitch、TaskCreated、TaskCompleted、WorktreeCreate、WorktreeRemove）；为 Hook 注册表增加总开关、阻塞监听器并行/串行策略与后台任务并发上限；将项目指令加载限制与 Todo 限制从代码常量抽取为配置中心键。暂不引入 Elicitation/ElicitationResult/MessageDisplay/UserPromptExpansion/PreSkillShellCommand/TeammateIdle 等无当前完整执行链的事件，避免“有枚举无触发”的假 Hook。

## 1. 问题与约束

### 1.1 要解决的问题

1. **Hook 事件覆盖不足**：当前 26 个事件缺少权限拒绝、指令加载、文件变更、通知、配置热重载、模型切换、任务创建/完成、worktree 创建/移除等主流 Agent 已提供的关键观察/阻断点；配置化 Hook 无法订阅这些事件。
2. **Hook 策略不可配置**：`HookRegistry` 始终启用全部监听器、阻塞监听器始终并发执行、后台监听器 `tokio::spawn` 无并发上限，缺少 `hooks.enabled`、`hooks.parallel_listeners`、`hooks.max_background_tasks` 等策略配置，无法按项目/用户调节行为与资源边界。
3. **配置项仍散落在代码常量**：项目指令加载器的目录数、单文件/总字节预算、缓存工作区数，以及 Todo 项数/字段长度限制仍为硬编码常量，无法通过配置中心/桌面设置调整。
4. **缺少统一的可配置事件接口**：部分事件（任务、worktree、文件变更、通知、模型切换）需要工具/运行时与 Hook 端口之间的明确契约，避免把 `HookRegistry` 直接泄漏进领域工具。

### 1.2 约束与不变量

- 0.x 开发期不保留旧事件/旧配置结构兼容；`PROTOCOL_VERSION` 固定 `0.1.0`，本轮不改协议 DTO/Schema。
- 事件必须有真实生产触发点；禁止新增只在测试中触发、生产不调用的“装饰事件”。
- 阻断语义按事件安全性明确：`PreModelSwitch`、`TaskCreated`、`TaskCompleted`、`WorktreeCreate`、`WorktreeRemove` 可在副作用前阻断；`PostModelSwitch`、`InstructionLoaded`、`FileChanged`（工具驱动后）、`Notification`、`ConfigChange`（重载已完成后）为观察/反馈事件，不伪造可回滚保证。
- 所有新增可调参数进入配置中心 `config_definitions/config_values/config_history`，运行时校验并热更新；默认值保持当前行为语义。
- 工具仍然只能通过 `ToolExecutor` 管线执行；Hook 事件不绕过策略、审批、执行环境与审计。
- 不新增第三方依赖，继续使用现有 `tokio`、`futures-util`、`regex`、`serde_json`、SeaORM 配置中心。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-31；提交号取自 `references/<project>` 当前 HEAD。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d37` | 最高 | `mods/types/claude-code.d.ts`：`PermissionDeniedHookInput`、`InstructionsLoadedHookInput`、`FileChangedHookInput`、`NotificationHookInput`、`ConfigChangeHookInput`、`PreModelSwitchHookInput`/`PostModelSwitchHookInput`、`TaskCreatedHookInput`/`TaskCompletedHookInput`、`WorktreeCreateHookInput`/`WorktreeRemoveHookInput`、`TeammateIdleHookInput`、`Elicitation*`；`examples/hooks/`；官方文档 `https://code.claude.com/docs/en/hooks`（2026-12-28） | Hook 事件按生命周期全域覆盖；Pre 事件可阻断/改写，Post 事件观察；`PostToolUse` 可并行、`PostToolBatch` 每批一次；async/timeout；配置源 matcher、通知类型 matcher | TypeScript 类型与示例；无完整运行时源码 | **采用**：事件命名与 payload 字段语义、Pre/Post 阻断策略；**不采用**：本轮不引入 Elicitation/UI 展示/斜杠命令展开等无完整链路事件，也不照搬 Claude 专有扩展全集 |
| openclaude | `02223d95c6` | 最高 | `src/entrypoints/sdk/coreTypes.generated.ts:291` `HookEvent` union；`src/types/hooks.ts`；`src/utils/hooks/AsyncHookRegistry.ts`；`src/Tool.ts:515-517,871-881`；`src/tools/BashTool/readOnlyValidation.ts`；`src/services/tools/toolOrchestration.ts` | 28+ Hook 事件 union；同步/异步 Hook 注册、超时、pending 查询；工具参数级 `isConcurrencySafe(input)` 默认 false；连续只读聚批、写独占 | TypeScript/Bun；Hook/工具安全大量单测 | **采用**：事件超集思路、同步/异步注册与超时、参数级并发；**不采用**：shell-quote/tree-sitter 大型解析栈，本轮继续保守 allowlist |
| codex | `c38deaad74` | 高 | `codex-rs/protocol/src/hooks.rs`；`codex-rs/hooks/src/lib.rs`（14 事件，命令 Hook timeout/async/输出限制）；`codex-rs/core/src/tools/parallel.rs`；`codex-rs/tools/src/tool_executor.rs` | 事件与命令 Hook 配置；并行读锁/独占写锁；MCP read_only_hint 并行 opt-in | Rust workspace；parallel/hooks 测试 | **采用**：Hook 命令超时/输出限制、并行/独占互斥、配置项边界；本轮补齐任务/文件/权限事件；不采用其仅静态并发声明 |
| crush | `815e0190c7` | 高 | `internal/hooks/events.go`、`runner.go`、`hooked_tool.go`；`docs/integrations/hooks/index.md` | 13 事件；Hook 并行执行但按配置顺序聚合；pre allow/deny/rewrite、post rewrite/feedback；`PostToolUseFailure` | Go；Hook 文档与测试 | **采用**：并行执行 + 配置顺序确定性聚合、pre/post 改写语义；本轮继续沿用现有 `merge_outcomes` |
| gemini-cli | `65067659da` | 高 | `docs/hooks/writing-hooks.md`；`evals/concurrency-safety.eval.ts`；`integration-tests/hooks-agent-flow.test.ts` | stdin JSON/stdout JSON/exit 2 决策协议；stderr 日志；并发安全评测 | TypeScript/Node；Hook 集成测试 | **借鉴**：结构化决策与退出码、Hook 并发安全评测；不采用其全部事件集合 |
| opencode | `b12e47f12d` | 高 | `packages/core/src/plugin/hooks.ts`；`packages/core/src/tool.ts:259-300` | 分领域插件 Hook；`tool.execute.before` 可失败拒绝、`after` 观察；系统提示要求独立工具并行 | TypeScript/Effect | **采用**：分域事件与 pre/post 语义；不采用 Effect 运行时依赖 |
| grok-build | `2bdd1d6a63` | 中高 | `crates/common/xai-tool-protocol/src/turn_hook.rs`；`crates/codegen/xai-hooks-plugins-types/src/lib.rs`；`crates/codegen/xai-grok-hooks/src/runner/mod.rs` | turn before/after 自定义 Hook、Stop/StopFailure/StopCancelled 分类、EventTraits | Rust；serde 往返测试 | **借鉴**：turn 终止分类与轻量 payload；不采用 fire-and-forget 替代需阻断事件 |
| minimax-code | `83d6ef829e` | 高 | `packages/local-runtime/src/hooks/engine/*`；`docs/hooks.md` | Hook 引擎；SessionStart/UserPromptSubmit/PreToolUse/PermissionRequest/PostToolUse/Subagent*/PostCompact/Stop；SessionEnd best-effort | TypeScript；Hook 文档/测试 | **借鉴**：Hook 展示消息与模型上下文分离、best-effort 边界；不采用 TUI 细节 |
| qwen-code | `b41dd7011d` | 高 | `docs/plans/hook-execution-records-e2e.zh-CN.md` | Hook 执行记录区分成功/exit-2/错误/超时/取消/异步派发；并行 Hook 计数；turn/prompt 归属 | TypeScript/Vitest | **借鉴**：超时/取消/派发语义与观测；本轮不新增持久 Hook 执行记录表 |
| pi | `a6f957f279` | 中 | `packages/agent/src/agent-loop.ts:683-870`；`packages/agent/src/types.ts:269-455` | `beforeToolCall`/`afterToolCall` 围绕统一工具管线，hooks 可拦截/改写 | TypeScript；AgentLoop 测试 | **借鉴**：统一工具管线与 before/after；不采用扩展 API 形态 |
| openhands | `d013c64a6b` | 中 | `openhands/events/`、`openhands/core/`、`openhands/runtime/`（检索 Hook/并发安全无直接事件总线） | 事件流驱动 runtime；沙箱/远程 runner | Python；runtime/事件测试 | **不采用**：远程 runtime 与事件模型过重；作为反面证据说明不要为 Hook 引入独立 runtime |
| deepseek-harness | `e018ed8b99` | 高 | `docs/config-catalog.md:127-130`（`maxParallelToolCalls`）、`:2543-2608`（Claude/Codex Hook 适配、`hookTimeoutMs`、stderr 截断） | 插件化 Hook 适配；最大并行工具数配置；Hook 结果事件 | TypeScript monorepo | **借鉴**：超时/输出截断/并行上限配置化；不引入多包插件框架 |
| cline | `9989d14323` | 中高 | `docs/customization/hooks.mdx`；`sdk/examples/hooks/PreToolUse_*.ts`、`PostToolUse.ts` | Hook 示例覆盖 PreToolUse 改写/阻断、PostToolUse；SDK 工具创建 | TypeScript SDK | **借鉴**：PreToolUse 改写/阻断用例；不采用 SDK Hook 绑定形态 |
| aider | `5dc9490bb3` | 低 | 检索 `references/aider`（`cmd`/`coders`/`tests`）未发现 Hook 总线/参数级并发声明 | Python CLI/Coder | 仅编辑/repo-map 参考 | 已检查排除 |
| goose | `bdaead1654` | 低（已降权） | `documentation/docs/guides/context-engineering/hooks.md`、`examples/plugins/hello-hooks/` | Go 插件 hooks；非本轮优先池 | Go/MCP 插件 | 已检查排除，不作为设计依据 |
| rig | `96958b725c` | 高（Rust 架构） | `crates/rig-agent/src/agent/hook.rs`（AgentHook/HookStack）；`crates/rig-agent/src/agent/runner.rs:228-262`（tool_concurrency/Touches）；`crates/rig-core/src/tool/footprint.rs` | typed HookStack 组合；并发上限 + 读写脚印等待图；按调用顺序提交 | Rust；并发集成测试 | **借鉴**：HookStack 组合、资源脚印扩展点；本轮不实现全工具路径脚印 |
| system-prompts-leaks | `b805324127` | 非实现 | 系统提示词语料库 | 无运行时/Hook/配置实现 | Markdown/JSON | 已检查排除 |

> `references/` 全部目录均已检查；`goose` 已按用户要求降权，`system-prompts-leaks` 非 Agent 工程。

## 3. 网络检索记录

`web_search` 工具本次仍不可用（provider 错误）；按规则使用 `curl.exe` 直接抓取官方文档/源码/API，均于 2026-12-31 执行。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-31 | Claude Code Hooks 官方参考：事件全集与阻断语义 | `https://code.claude.com/docs/en/hooks`（200，2,809,962 bytes；`dateModified: 2026-12-28`） | 官方文档 2026-12-28 | 官方事件包括 `PermissionDenied`、`InstructionsLoaded`、`FileChanged`、`Notification`、`ConfigChange`、`PreModelSwitch`/`PostModelSwitch`、`TaskCreated`/`TaskCompleted`、`WorktreeCreate`/`WorktreeRemove`、`TeammateIdle`、`Elicitation*` 等；Pre/Post 决策能力不同 | 决定新增事件集合与阻断/观察边界 |
| 2026-12-31 | PydanticAI Hooks 生命周期 | `https://ai.pydantic.dev/hooks/`（200，260,533 bytes） | 官方在线文档 | before/after run/model/tool、wrap_run、on_run_error、Hook timeout；run 级包装 | 证明按阶段事件 + 超时/失败策略；本轮不引入 wrap 语义 |
| 2026-12-31 | OpenAI Agents SDK 工具/运行 Hook | `https://openai.github.io/openai-agents-python/tools/`（200，273,857）、`/running_agents/`（200，275,005） | 官方在线文档 | RunHooks/AgentHooks、工具并发/超时/审批、call_model_input_filter、max_turns | 对照 Hook 生命周期与并发上限配置 |
| 2026-12-31 | AgentScope Hook/Middleware | `https://doc.agentscope.io/tutorial/task_hook.html`（200，50,657）、`/task_middleware.html`（200，71,585） | 官方文档 | Hooks 覆盖 agent reply/reasoning/acting 前后；Middleware pre/post；并发 workflow | 验证事件按 reasoning/acting/工具阶段分层 |
| 2026-12-31 | crates.io 基础依赖成熟度 | `https://crates.io/api/v1/crates/tokio`（200） | tokio 1.55.1（workspace 1.54.1） | 继续复用 Tokio 运行时与超时/信号量；不新增依赖 | 配置/事件实现复用现有依赖 |
| 2026-12-31 | 理论：ReAct | `https://arxiv.org/abs/2210.03629`（200） | Yao et al., 2022 | 推理/行动交替，工具观察驱动后续步骤 | 解释 model/tool/batch/turn 事件层级 |
| 2026-12-31 | 理论：Reflexion | `https://arxiv.org/abs/2303.11366`（200） | Shinn et al., 2023 | 语言反馈改进后续行为 | Stop/PermissionDenied/Notification 反馈与恢复 |
| 2026-12-31 | 理论：CoALA | `https://arxiv.org/abs/2309.02427`（200） | Sumers et al., 2023 | 工作记忆/长期记忆/程序记忆/行动空间分层 | 指令/上下文/记忆/技能 Hook 的事件分层 |
| 2026-12-31 | CWE-78 OS 命令注入 | `https://cwe.mitre.org/data/definitions/78.html`（200） | MITRE | shell 拼接/解析差异导致命令注入 | 继续保留 `run_command` 保守只读分类；Hook 命令禁止 shell 拼接 |

## 4. 外部 Agent 框架对比

| 框架/项目 | 版本/提交 | 架构与机制 | 优势 | 代价/风险 | 适配性 |
|---|---|---|---|---|---|
| Claude Code | 官方 2026-12-28；本地 `ff48a07d37` | 39+ 生命周期事件；Pre 可阻断、Post 观察；async/timeout；按配置源/工具名 matcher | 事件覆盖最完整，命名稳定，阻断语义清晰 | 含 UI/斜杠命令/auto classifier 专有事件，无法全部映射 | 高：作为事件命名与 payload 字段主基线；只落地有真实链路的子集 |
| OpenClaude | `02223d95c6` | 28+ 事件 union；同步/异步 Hook registry；参数级并发安全；Bash 安全分析 | Hook 运行时与工具并发实现完整，TypeScript 可读 | shell 解析栈较重，部分为专有扩展 | 高：采用事件超集、异步超时与保守安全分析 |
| Codex | `c38deaad74` | 14 事件 + 命令 Hook 配置；并行读写锁 | Rust 实现接近本项目；资源边界清晰 | 事件覆盖较 Claude 少 | 高：采用命令 Hook 配置字段与并行/独占语义 |
| Crush | `815e0190c7` | 13 事件；并行执行、配置顺序聚合 | 事件聚合确定性好；pre/post 改写明确 | 事件较少；Go 实现 | 高：采用并行执行 + 配置顺序合并 |
| PydanticAI | 在线文档 2026-12-31 | before/after run/model/tool + wrap_run + timeout | 阶段模型清晰；错误/超时语义完整 | run wrapper 复杂，增加控制流耦合 | 中高：采用 before/after 与超时，不引入 wrap |
| OpenAI Agents SDK | 在线文档 2026-12-31 | RunHooks/AgentHooks、工具并发/审批、输入过滤 | 生命周期与工具治理组合完整 | 偏 Python SDK；事件粒度较粗 | 中高：对照生命周期与并发上限 |
| AgentScope | 在线文档 2026-12-31；arXiv:2402.14034 | reasoning/acting 前后 Hook + Middleware + 并发 workflow | 明确区分 agent 认知阶段与工具执行 | Python 框架抽象，无 Rust 直接复用 | 中高：对照 reasoning/acting 阶段分层 |
| rig-core | `96958b725c` | AgentHook/HookStack + `Touches` 资源脚印 | Rust typed Hook 组合；资源冲突并发最先进 | `Touches` 需全工具路径解析 | 高：借鉴 HookStack/脚印扩展点，本轮不落地全量脚印 |
| LangGraph / AutoGen | 外部直抓页面失败/内容过少 | 候选池已检查，无有效本次证据 | — | 不用模型记忆替代 | 本轮排除，记录检索限制 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理与行动交替，工具结果进入下一轮 | Turn/Model/Tool/Batch 事件分层；任务与文件事件发生在行动阶段 | 不规定事件协议或阻断语义 |
| Reflexion（arXiv:2303.11366） | Shinn et al., 2023 | 语言反馈可改进后续决策 | Stop 反馈续跑、PermissionDenied/PostToolBatch 观察与上下文注入 | 需要可靠评估信号；不保证所有 Hook 反馈都有效 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作/长时/程序记忆与行动空间分层 | InstructionsLoaded 对应程序性指令加载；Prompt/Context/Notification 分层 | 非工程规范 |
| MCP 2025-11-25 | Model Context Protocol | 工具/资源/提示词与用户交互语义 | Elicitation 相关事件列入后续（当前无自动作答 UI 闭环） | 不把外部协议类型泄漏进内部事件 |
| CWE-78 | MITRE | 不可信输入进入 shell 可导致命令注入 | Hook 命令 argv 化、`run_command` 保守只读分类；事件配置不拼接 shell | 不等于 OS 沙箱；策略/审批仍是主边界 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| `tokio`（已用） | workspace `=1.54.1`（最新 1.55.1） | MIT | 1.43B+ 下载 | 2026-12-27 | 活跃 | 超时、信号量、后台任务、原子计数 | 完整 | 已在用 | 复用；后台并发上限用原子计数/任务 guard，不新增依赖 |
| `futures-util`（已用） | workspace `=0.3.34` | MIT OR Apache-2.0 | 1.38B+ 下载 | 2026-08-11 | 活跃 | `join_all` 阻塞监听器并行/顺序调度 | 完整 | 已在用 | 复用 |
| `regex`（已用） | workspace `=1.13.2` | MIT OR Apache-2.0 | 1.64B+ 下载 | 2026-11-19 | 活跃 | Hook matcher 校验 | 完整 | 已在用 | 复用 |
| `serde_json`（已用） | workspace `=1.0`（最新 1.0.158） | MIT OR Apache-2.0 | 1.96B+ 下载 | 2026-12-30 | 活跃 | 新事件 payload JSON 映射 | 完整 | 已在用 | 复用 |
| SeaORM / 配置中心（已用） | workspace 固定 | MIT/Apache-2.0 | 项目既有持久化 | 持续维护 | 已审计 | 新配置键定义/历史/作用域 | 完整 | 已在用 | 复用；不新增表 |
| 外部 EventBus/插件框架 | 未选定 | — | 参考项目多为内置 Hook/Event 系统 | — | — | 引入会复制运行时/破坏端口边界 | — | 不匹配 | 不采用；继续用 `EventListener`/`HookRegistry` 端口 |

**自研边界**：新增事件 payload/策略/配置解析属于领域模型与端口编排；不重复实现运行时、配置存储、正则匹配或 Hook 执行框架。全部新增配置沿用 SeaORM 配置中心与现有校验/热重载链路。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）**：增量补齐有真实触发链路的 11 个 Hook 事件，全部接入运行时/工具/配置链路；Hook 注册表增加 `enabled`、`parallel_listeners`、`max_background_tasks` 配置；抽取项目指令与 Todo 限制配置。
2. **方案 B**：一次性复制 Claude Code 全量 39+ 事件（含 Elicitation、MessageDisplay、UserPromptExpansion、PreSkillShellCommand 等）与全部 payload。
   - 收益：事件表最全；代价：多个事件当前没有对应运行时/UI/斜杠命令链路，只能写空壳或伪造触发，违反“禁止假实现”与“不写孤立组件”；拒绝。
3. **方案 C**：引入外部事件总线/插件运行时，把 Hook 外置为独立进程/消息总线。
   - 收益：隔离强；代价：引入新依赖与运维复杂度，当前本地单进程 Agent 无此需要，且会破坏既有 `HookRegistry` 端口与审计；拒绝，列为后续可选适配器。

### 7.2 推荐方案

- 推荐：**方案 A**。
- 新增事件与阻断语义：
  | 事件 | 触发点 | 阻断/反馈语义 |
  |---|---|---|
  | `PermissionDenied` | 策略拒绝、审批 Hook 阻断、用户拒绝/审批过期 | 观察 + 附加上下文 |
  | `InstructionsLoaded` | 每次模型步发现新的项目/用户指令文件时（按 turn 去重） | 观察 + 附加上下文 |
  | `FileChanged` | `write_file`/`edit_file`/`delete_file`/`move_file` 成功执行后（工具驱动，不是文件系统 watcher） | 观察 + 附加上下文 |
  | `Notification` | 后台任务完成、子代理完成、团队消息投递、Cron 注入 | 观察 + 附加上下文 |
  | `PreModelSwitch` | 恢复策略自动 fallback 切换模型前 | 可阻断（拒绝切换，返回原始错误）；观察/注入 |
  | `PostModelSwitch` | 模型切换成功后 | 观察 + 附加上下文 |
  | `TaskCreated` | `task_create` 写库前 | 可阻断创建 |
  | `TaskCompleted` | `task_update` 将任务置为 completed 且 CAS 成功前 | 可阻断完成（任务保持原状态） |
  | `WorktreeCreate` | `create_worktree` 创建前 | 可阻断创建 |
  | `WorktreeRemove` | `remove_worktree` 删除前 | 可阻断删除 |
  | `ConfigChange` | 配置热重载成功发布后 | 观察（重载已生效，不宣称可回滚） |
- 新增 Hook 配置键：`hooks.enabled=true`、`hooks.parallel_listeners=true`、`hooks.max_background_tasks=16`（1..=256）。
- 新增配置中心抽取：`instructions.max_dirs`、`instructions.max_file_bytes`、`instructions.max_total_bytes`、`instructions.max_cached_workspaces`、`instructions.max_tracked_dirs`；`todo.max_items`、`todo.max_content_chars`、`todo.max_active_form_chars`（范围 1..=200，与既有工具 schema 保持一致）；`worktree.git_timeout_ms`、`worktree.gh_timeout_ms`（1000..=600000）。
- 自研边界：仅领域事件编排、Hook 策略与配置读取；不引入新 crate，不复制 Claude Code 源码。

## 8. 用户确认

- 确认方式：当前会话无选项式 ask-user-question 工具；用户以 `/goal` 明确要求“评估差距、补齐追平、循环迭代、重点补齐配置项目与 Hook 事件、抽取常量/接口/策略为配置”。按规则记录无法询问原因并采用推荐方案 A。
- 关联 ADR：`docs/adr/0042-harness-config-hook-parity.md`。

## 9. 实现边界、风险与不采纳项

- 目标/非目标：
  - 目标：上述 11 个事件 + 3 个 Hook 策略配置 + 8 个 Instructions/Todo 配置抽取，全部生产接线、配置种子、解析校验、事件 payload/JSON、审计指标与测试。
  - 非目标：不实现 Elicitation/ElicitationResult（等待桌面/UI 交互闭环）、MessageDisplay（等待 TUI/桌面渲染链路）、UserPromptExpansion/PreSkillShellCommand（当前无斜杠命令/skill shell 执行）、TeammateIdle（需要完整团队质量门控语义）；不实现文件系统 watcher；不实现持久 Hook 执行记录表。
- 自否定与风险：
  - `FileChanged` 不是 OS watcher，若把它描述为外部文件变更会误导；文档与 payload 明确 `source=tool`，后续接入 watcher 时可以独立事件源/同一事件扩展。
  - `ConfigChange` 在重载成功后触发，无法像 Claude 那样阻止重载；本轮只做观察，阻止语义若需要必须引入“预重载校验”链路并单独 ADR。
  - `TaskCreated` 写入前触发，此时尚无 task_id；payload 允许 `task_id: None`，与 Claude 的完整输入存在差异，换取真实阻断能力。
  - `InstructionsLoaded` 以 turn 内首次见到的路径去重，跨 turn 会再次触发（符合“进入上下文”而不是“磁盘加载一次”的语义）；后续可加 session 级缓存指纹。
  - 后台任务上限采用有界计数器而非 Tokio Semaphore，支持热更新且不引入锁等待；超过上限时丢弃该后台监听器并记录 `hook.background.dropped` 指标，避免任务风暴。
  - 顺序监听器模式可能降低事件吞吐，但提供确定性副作用顺序；默认保持并行（与现有行为一致）。
- 不采纳项：不复制 Claude 源码；不新增依赖；不新增 `StepStart`/`ToolInit` 重复事件；不为没有真实触发点的事件造枚举。

## 10. 验收与回归计划

- 事件：`src/testing/hooks.rs` 覆盖全部 `HookEvent::ALL` 构造与聚合；新增事件 payload/JSON 映射测试；`audit_hook` 指标覆盖全部事件。
- 配置：`tests/hook_config.rs` 更新为 8 条 hooks 种子并覆盖新标量/覆盖/非法值；新增 `tests/instructions_todo_config.rs` 覆盖 8 条 Instructions/Todo 种子、覆盖、校验与热更新。
- 接线：
  - `tests/s20_hooks_lifecycle.rs` 或新增 `tests/hook_event_wiring.rs` 覆盖 PermissionDenied、InstructionsLoaded、FileChanged、Notification、Pre/PostModelSwitch、ConfigChange；
  - `tests/tasks.rs`/`tests/worktree_tools.rs` 或新增测试覆盖 TaskCreated/TaskCompleted/WorktreeCreate/WorktreeRemove 阻断；
  - `tests/hook_config.rs` 或 `tests/tool_scheduling.rs` 覆盖 `hooks.enabled`、`parallel_listeners`、`max_background_tasks`。
- 门禁：`cargo xtask check`（schema/fmt/clippy/test/doc）。
