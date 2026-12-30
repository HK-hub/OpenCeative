# 调研与决策：会话目标（Goal）子系统与自动续跑

- 日期：2026-12-30
- 关联设计：`docs/design/harness/21-目标设定与自动续跑.md`
- 关联 ADR：`docs/adr/0030-goal-subsystem.md`
- 关联规则：`AGENTS.md` 第 9、10 节、`docs/rules/reference-research.md`
- 用户问题：当前 OpenCreative 尚不支持会话级 Goal 目标设定；要求调研 Claude Code、Codex、OpenCode 等主流 Agent 的实现方案、技术细节与源码，再完成研究与实施。

## 1. 问题与约束

- 要解决的问题：
  1. **目标持久化**：会话级、单一 Goal（objective + 状态机 + 轮次/Token 预算 + 无进展计数 + revision CAS），跨 turn、压缩、重启保持，并在事件流派发状态变更供 TUI/桌面端展示。
  2. **模型工具**：对齐主流 Agent 的 `get_goal` / `create_goal` / `update_goal` 工具语义，模型可读取目标、在用户明确要求时创建、报告完成/阻塞/暂停。
  3. **用户控制面**：JSON-RPC `goal.get/set/pause/resume/clear`，接入 controller 租约校验，后续 CLI/TUI/桌面端可直接调用。
  4. **自动续跑**：一轮 turn 结束后若目标仍为 `active` 且允许自动续跑，driver 在同一 turn 守卫内继续下一轮目标 turn（注入续跑提示词），直到完成、阻塞、暂停、预算耗尽、无进展或取消。
  5. **上下文注入**：每模型步注入 `<session_goal>` 片段（objective 视为不可信任务数据并转义），压缩后仍会重新装配。
  6. **配置化**：6 条 `goal.*` 配置进入配置中心（seed + RuntimeConfig + HarnessSettings + 作用域覆盖），可按项目/模式/Agent Profile/会话覆盖。
- 必须遵守的架构、安全与兼容边界：
  - `PROTOCOL_VERSION` 固定 `0.1.0`，破坏性协议变更直接重新生成 schema 并删除旧实现，不保留兼容别名。
  - `oc-protocol` 不依赖 Core/IO；`oc-agent` 保持纯状态机；`oc-core` 是唯一组合根；SQLite 仅经 SeaORM 2 + DDD 仓储访问；多语句写同一事务并追加事件。
  - 生产 `.rs` ≤ 400 行（目标 ≤ 300）、单函数体 ≤ 50 行、一工具一目录、测试集中在 `tests/` 与 `src/testing/`。
  - 禁止魔法字符串/数字：工具名、状态、事件名、事件载荷键、限额全部常量化；配置进入数据库配置中心。
  - 复用优先：本批不引入任何新的 Rust 依赖，复用现有 `SeaORM 2`、`uuid`、`serde`/`serde_json`、`tokio`、`tracing` 与既有 DDD/事件/上下文/工具基础设施。
  - 外部协议保持兼容；内部类型不做旧方案兼容，不保留 `goal` 旧字段/旧表/旧名称。
- 已有 ADR/不变量：Session Todo 的“单事务替换 + 追加事件”模式（`session_todos` + `TodoUpdated`）；Task 的 CAS revision 模式；`UnitOfWork` 与 `SessionSummary` 投影；`ContextFragmentProvider` 优先级投影；`TurnRegistry` 单活 turn 守卫。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-30（提交号经 `git -C references/<name> rev-parse --short HEAD` 核对）。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| codex | `c38deaa` | 高 | `codex-rs/tools/src/goal_spec.rs`；`codex-rs/state/src/model/thread_goal.rs`；`codex-rs/state/src/runtime/goals.rs`；`codex-rs/state/goals_migrations/0001_thread_goals.sql`；`codex-rs/state/migrations/{0029_thread_goals,0033_thread_goal_stopped_statuses}.sql`；`codex-rs/ext/goal/src/{extension,runtime,tool,steering,accounting}.rs`；`codex-rs/ext/goal/templates/goals/{continuation,budget_limit,objective_updated}.md`；`codex-rs/core/src/context/user_goal.rs`；`codex-rs/protocol/src/protocol.rs`；`codex-rs/app-server/src/request_processors/{thread_goal_processor,thread_goal_user_context,thread_fork_goal}.rs`；`codex-rs/tui/src/chatwidget/{goal_status,goal_menu}.rs` | `thread_goals` 表（thread_id PK、goal_id、objective、status、token_budget、tokens_used、time_used_seconds、时间戳）；状态 `active/paused/blocked/usage_limited/budget_limited/complete`；单 thread 单 goal；`create_goal` 仅用户/系统明确要求创建，`objective` 上限 4000 字符；已有未完成 goal 失败、complete 可替换；`update_goal` 仅 `complete/blocked/paused`，`paused` 仅用户要求，`blocked` 需同一阻塞连续 ≥3 个 goal turn；thread idle 时 `continue_if_idle` 以 `turn_trigger="goal"` 启动续跑 turn；`GoalAccountingState` 记录 token/time/失败/空 turn/进展，达到 token budget 原子切 `budget_limited` 并注入 `budget_limit` 引导；连续 3 次失败/空响应停止；`user_goal.rs` 将 objective 作为 host-annotated untrusted 上下文（>700 bytes 整体省略）；app-server 支持 set/get/clear 与 `ThreadGoalUpdated/ThreadGoalCleared` 通知；fork 专门处理 goal | Rust；`goals_migrations` 独立迁移目录、状态机/计费/steering 模板事件测试、TUI 状态与菜单 | **采用**：单会话单 goal、状态枚举（去掉 usage_limited）、`get/create/update` 工具语义、4000 字符上限、完整/阻塞/暂停规则、token 预算 `budget_limited`、连续无进展暂停、续跑提示词模板、untrusted objective 注入、GoalUpdated/GoalCleared 事件。**不适用**：`usage_limited`（本项目的额度/配额属 Provider 层恢复，不进入 goal 状态）、fork goal 专属处理、TUI 组件 |
| openclaude | `02223d9` | 高 | `src/services/goal/{types,state,controller,evaluator,instructions,persistence,status,sdk}.ts`；`src/commands/goal/{index,goal}.ts`；`src/query/stopHooks.ts`；`src/query/test/stopHooks.goal.test.ts`；`src/query/test/goalContinuation.test.ts` | `/goal <condition|status|pause|resume|clear>`（clear 别名 stop/off/reset/none/cancel）；`GoalState{id,condition,status(active|paused|achieved|cleared),turnCount,maxTurns(50),lastEvaluatedMessageUuid,lastDecision,lastReason,evaluatorFailures}`；Stop hook 后 `evaluateGoalAfterTurn` 调用小模型 evaluator 输出 JSON `complete/confidence/reason/next_instruction`，2 次解析失败暂停；未完成生成 continuation user meta message；完成 marked achieved；达到 maxTurns 暂停；交互弹窗/后台/超预算时跳过或暂停；evaluator 只读最近 24 条限长对话；persistence 失败不改变内存状态 | Bun/TS；stopHooks/goalContinuation 单测 | **采用**：命令词表（set/status/pause/resume/clear）、`maxTurns` 默认 50、状态展示字段（lastDecision/lastReason）、重启/异常不崩溃、持久化失败不改内存。**不采用**：小模型 evaluator 作为默认（增加额外模型调用与不确定判定；保留为可替换 `GoalContinuationPolicy` 扩展点） |
| opencode | `b12e47f1` | 高 | `packages/core/src/plugin/goal.ts`；`packages/schema/src/goal.ts`；`packages/core/src/plugin/goal/{kickoff,continuation,judge,reminder}.txt`；`CHANGELOG.md`（约 2097/2116 行 `/goal` 介绍） | `/goal <objective>|pause|resume|clear`；`MAX_OBJECTIVE=4000`、`MAX_ROUNDS=50`、`MAX_STALLS=3`、`WAIT_LIMIT=30min`；`State{id,objective,status(active|paused|complete),reason,rounds,maxRounds,stalls,boot,updatedAt}` 按 session 存储，children/forks 默认无 goal；turn 结束 idle hook 触发 reviewer 模型 JSON 判定 `done|continue|blocked|paused|wait`；`done→complete`、`continue→下一轮 synthetic continuation`；连续无进展/相同理由 3 次 → paused；`wait` 等待后台任务，后台工作未完成时不评估；重启因 `boot` 变化将旧 active 置 paused；compaction 后 step hook 注入 reminder；未设 goal 不触发；ACP 经 `session_info_update` 的 `opencode/goal` 同步 | Effect/TS；goal 插件与 schema 测试 | **采用**：objective 4000 / rounds 50 / stalls 3 默认、子会话默认无 goal、后台任务运行时不评估（本项目在同一 turn 内天然顺序执行）、压缩后重新注入 goal 上下文、状态词表与 reason。**不采用**：`boot` 强制暂停重启前 active goal（本项目倾向保留 active，下一次用户 turn 继续）、`wait` 状态与 reviewer 模型 |
| claude-code | `ff48a07` | 高 | 官方文档 `https://code.claude.com/docs/en/goal`（HTTP 200）；`https://code.claude.com/docs/en/commands`（HTTP 200）；`CHANGELOG.md` 多处 `/goal` 记录（约 69/133/370/7246/7553/8355/10539 行） | `/goal` 设置 completion condition，每 turn 结束独立小模型 evaluator 判 `Not yet met | Met | Impossible`；未达成继续新 turn，达成或不可能则清除/结束；条件上限 4000 字符（早期 8000）；可用 “or stop after 20 turns” 限定；状态显示运行时间、轮数、token 花费与最近 reason；`/goal clear` 及别名，`/clear` 新会话清除；`--continue/--resume` 恢复 active goal 并重置轮次/计时；后台 subagent/shell 运行时跳过评估；30 分钟 check-in 退避（30m→1h→2h）；不可修复错误清除 goal、其他错误重试 3 次后暂停、usage limit 等待恢复；文档说明 `/goal` 是 session-scoped prompt-based Stop hook 包装，不改变权限模式 | 闭源；官方文档 + CHANGELOG + 提示词语料 | **采用**：会话作用域、clear 语义、完成判定需审计、恢复会话保留 active goal、不改变权限模式、展示轮数/token/reason。**不采用**：evaluator 模型判定作为默认（改为模型工具自报 + 主机状态机，保留策略端口）、30 分钟退避、usage limit 状态 |
| qwen-code | `b41dd701` | 高 | `packages/core/src/goals/{goal-protocol,goal-reducer,goal-runtime,goal-tools,goal-continuation-prompt,goal-persistence,goal-verifier,goal-turn-context,goal-evidence,goal-card,goal-wire}.ts`；`packages/core/src/config/goal-limits.ts` | `GoalRecord{revision,goalId,status(active|paused|blocked|usage_limited|complete),objective,token/turn/active-time 预算与 usage,noProgressTurns,lastReason,limitKind}`；`GOAL_NO_PROGRESS_TURN_LIMIT=3`、默认 token budget 30M；三种预算（token/turn/active-time）；resume/edit 可重新授权预算窗口、已花费累计；reducer 以 `expectedGoalId + expectedRevision` CAS 冲突报错；`get_goal`/`update_goal`（complete/blocked/waiting 提案 + reason，host verifier 在 turn 后验证）；持久化写 session transcript 的 `goal_state` 记录；续跑提示词用 `<goal_runtime_data>` untrusted 数据块；synthetic turn 不允许满足依赖用户输入的条件；compaction 后重发；`GoalTurnPermit(goalId+revision+turnId)` 版本保护 | TS；goal reducer/protocol/runtime 测试 | **采用**：revision CAS、turn/token 预算、noProgressTurns=3、blocked 审计、续跑提示词 untrusted 数据块、预算窗口 resume 语义、版本租约保护 turn 归属。**不采用**：transcript 内嵌 JSON 持久化（本项目 SQLite 独立表 + 事件）、active-time 预算、独立 host verifier（保留 `GoalContinuationPolicy` 扩展点） |
| minimax-code | `83d6ef8` | 高 | `packages/agent-modules/goal/src/{types,tool-defs,tool-impls,continuation,final-reply,objective-updated,store-port,verification/*}.ts`；`packages/agent-modules/goal/test/unit/thread-goal/*.test.ts` | `get_goal`/`create_goal`/`update_goal` 对齐 Codex；单会话单 goal，create 仅无 goal 或已有 complete 可替换；状态 `active|paused|blocked|complete|budget_limited|usage_limited` 与原因枚举；`update_goal` 支持 terminal 提案与显式预算修改（token/request/active_seconds，带 expectedGoalId/updatedAt）；host CAS + 可插拔 verifier（none/evaluator/subagent）；blocked 3 轮；SSE 推送 `thread_goal.updated` | TS；thread-goal 单测 | **采用**：工具名/语义对齐 Codex、状态原因文本、预算窗口修改、SSE/事件推送、verifier 作为扩展点。**不采用**：usage_limited、request/active_seconds 预算（后续可扩展）、多 verifier 组合 |
| deepseek-harness | `e018ed8b` | 高 | `packages/goal/{goal,command-goal,tool-goal,goal-round-driver}/src/*`；`packages/sdk/server/tests/goal-parity.spec.ts`；`packages/goal/tool-goal/tests/*` | `get_goal/create_goal/update_goal`；`update_goal` actions `edit|pause|resume|complete|blocked`；状态 `active|paused|blocked|complete` + `activation armed/disarmed`；resume/fork 后 active goal 自动 disarmed，用户再次 continue/resume 时由模型 `update_goal resume` 重新 arm；`create_goal` 可推断 direct human 长任务；blocked 需连续 3 个 goal rounds 且带 reason；`maxGoalRounds`；goal round driver 生成 `<goal_round>` 续跑提示 | TS/Cordis；goal parity 测试 | **采用**：`<goal_round>` 结构化续跑提示、blocked 3 轮 + reason、回合上限。**不采用**：armed/disarmed 双状态（本项目用 `active/paused` 显式状态表达）、模型 edit 权限（用户 RPC 管理 objective） |
| rig | `96958b7` | 中高 | `corpus/base/src/session_goal.rs`；`corpus/base/src/session_goal/tests.rs`；`corpus/base/src/lib.rs` | `/goal <text>` 设置、`/goal` 显示、`/goal clear` 清除；goal 作为不可变 session 资源持久化，每次变化插入新值并记入 session log；每个 agent（含 subagent）系统提示词 PromptSection（`ORDER_GOAL=260`）注入；模型无工具可修改；resume label 与状态栏展示 | Rust（Bevy ECS 插件） | **采用**：不可变/追加式持久化思想、提示词注入与压缩后保留、模型与用户职责分离（用户可改，模型仅按规则报告状态）。**不采用**：Bevy ECS 插件结构、`/resume` 标签与 TUI 状态栏 |
| grok-build | `2bdd1d6` | 高 | `crates/codegen/xai-grok-tools-api/src/slash_commands.rs`；`crates/codegen/xai-grok-tools/src/types/{tool_io,output}.rs`；`crates/codegen/xai-grok-shell/src/session/{acp_session.rs,events.rs,acp_session_impl/{turn,turn_end,run_loop}.rs}`；`crates/codegen/xai-grok-shell/src/session/acp_session_tests/goal/*`；`crates/codegen/xai-grok-sampling-types/src/conversation.rs` | `update_goal` 工具：`completed:true, message` 仅目标完全达成时调用；`blocked_reason` 报告无法自行解决的阻塞；`message` 记录进展；工具错误后继续；存在目标达成 classifier 验证阶段（`GoalClassifierNudge` 在 classifier 拒绝 `completed` 后注入提醒）；`GoalSummary` 触发总结 turn；goal compaction 后重新注入（`goal_compaction_reseed_tests`）；auto-wake 抑制 | Rust；goal ACP/compaction/classifier 测试 | **采用**：`update_goal` 文案（完成后才 complete、阻塞需 reason、进展 message）、compaction 后重注入 goal、拒绝过早 complete 的审计思路（本项目由 blocked 轮次门槛与工具说明约束）。**不采用**：独立 classifier 阶段（保留为策略/验证扩展点）、总结 turn |
| openhands | `d013c64` | 中 | `src/types/agent-server/core/events/conversation-state-event.ts`（`GoalStatus`、judge verdict、`ConversationStateUpdateEvent key:"goal"`）；`src/stores/goal-store.ts`；`__tests__/stores/goal-store.test.ts` | 后端 `/goal` 循环状态事件（running/complete/capped/interrupted）+ judge verdict（score/complete/missing），前端 zustand store 按 conversation 维护最近状态 | TS/React；store 单测 | **采用**：状态事件流投影到客户端、goal 状态 DTO 含 reason/verdict 信息、capped/interrupted 语义（本项目 `paused(last_reason=paused:max_turns)` 与 `paused(cancelled)` 对应）。**不采用**：前端 zustand 实现（桌面端后续按 shadcn 规范实现） |
| goose | `bdaead1` | 中 | `crates/goose/src/session/extension_data.rs:102-119`（`GoalState{goal,grind}` 扩展状态）；`crates/goose/src/agents/state_machine/ops_retry.rs`（GoalKind::Goal/Grind、clear/set 操作与状态机重试）；`crates/goose/tests/agent.rs` | 会话扩展数据持久化 `goal`/`grind` 字符串；状态机命令 `/goal`、`/grind` 设置/清除并触发 agent 循环；无结构化状态机/预算 | Rust；state machine 测试 | **采用**：goal 属于会话持久状态、可注入状态机操作。**不采用**：仅字符串无状态机/预算/工具的设计 |
| pi | `a6f957f` | 低 | `packages/durable`、`apps/p2` 检索 | 未发现一等 goal 功能（无 `/goal`、`create_goal`、goal 状态） | TS | 已检查排除：无对应实现 |
| cline | `9989d14` | 低 | `sdk/packages/core`、`apps/examples` 检索 | 未发现一等 goal 功能；仅插件/会话示例中出现 “goal” 词 | TS | 已检查排除：无对应实现 |
| crush | `815e019` | 低 | `internal/` 检索 | 未发现 `/goal` 或 goal 状态持久化 | Go | 已检查排除：无对应实现 |
| gemini-cli | `6506765` | 低 | `packages/core/src` 检索 | 未发现 goal 工具/状态机；只有 Todo/Plan 能力 | TS | 已检查排除：无对应实现 |
| aider | `5dc9490` | 低 | `aider/` 检索 | 无 goal/任务状态功能 | Python | 已检查排除：无对应实现 |
| system-prompts-leaks | `b805324` | 中 | `Google/antigravity/slash-commands/goal.md`；`Google/old/antigravity-cli.md`；`OpenAI/gpt-live-1.1.md`；`Meta/muse-code/muse-spark-1.3-muse-code.md` | 提供 `/goal` 命令文案与 goal 导向提示词片段（Antigravity `goal.md`、Meta Muse 目标提示）；非可运行实现 | 文本语料 | 仅作命名/提示词/命令语义证据，不复制正文 |

## 3. 网络检索记录

检索日期均为 2026-12-30。`web_search` 工具不可用；使用 `Invoke-WebRequest` / `curl.exe` 直接抓取并记录 HTTP 状态与关键内容。

| 日期 | 查询词/目的 | 来源 URL | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-30 | Claude Code `/goal` 官方行为 | `https://code.claude.com/docs/en/goal`（HTTP 200，340610 bytes，title “Keep Claude working toward a goal - Claude Code Docs”）；`https://code.claude.com/docs/en/commands`（HTTP 200，432434 bytes） | 当前官网文档 | `/goal` 设置完成条件，每 turn 结束小模型 evaluator 判 `Not yet met/Met/Impossible`；条件 ≤4000 字符；`/goal clear`；`--resume` 恢复 active goal 并重置轮次；后台任务运行时跳过评估；不可修复错误清除、其他错误重试 3 次后暂停、usage limit 等待恢复；不改变权限模式 | 会话作用域、clear/resume 语义、完成审计、暂停策略、不改变权限模式 |
| 2026-12-30 | ReAct 推理与行动交替理论 | `https://arxiv.org/abs/2210.03629`（HTTP 200，title `[2210.03629] ReAct: Synergizing Reasoning and Acting in Language Models`） | Yao et al., 2022 | 推理轨迹与行动交替、外部观察驱动下一步 | 续跑 turn 仍是 ReAct 循环：续跑提示作为用户轮输入，工具观察驱动进展 |
| 2026-12-30 | CoALA 认知架构 | `https://arxiv.org/abs/2309.02427`（HTTP 200，title `[2309.02427] Cognitive Architectures for Language Agents`） | Sumers et al., 2023 | 区分工作记忆、情节记忆、语义记忆、程序性记忆与决策/行动循环 | goal 作为持久工作记忆/任务状态，经上下文片段进入工作记忆，事件日志进入情节记忆 |
| 2026-12-30 | Reflexion 语言化反馈 | `https://arxiv.org/abs/2303.11366`（HTTP 200，title `[2303.11366] Reflexion: Language Agents with Verbal Reinforcement Learning`） | Shinn et al., 2023 | 语言化自我反思 + 跨回合记忆可提升后续决策 | 续跑提示携带上轮状态/reason/预算；`last_reason` 持久化供后续轮参考 |
| 2026-12-30 | AI Agents That Matter 评测严谨性 | `https://arxiv.org/abs/2407.01502`（HTTP 200，title `[2407.01502] AI Agents That Matter`） | Kapoor et al., 2024 | 只看成功率会忽略成本与可复现性；预算/成本约束是核心指标 | 将 token 预算、turn 上限、no-progress 计数作为一等控制面，避免无限循环与成本失控 |
| 2026-12-30 | AgentScope README / 架构 | `https://raw.githubusercontent.com/agentscope-ai/agentscope/main/README.md`（HTTP 200，14657 bytes） | main 分支（2026-10） | 2.0 面向 increasingly agentic LLM；提供 SOP（标准作业程序，多步任务）、TeamPipeline、Context 压缩、Toolkit；README 未发现内置 session goal（仅 SOP 执行流程） | 外部框架对比：SOP 偏预定义流程，非会话持久目标；验证“目标状态 + 执行循环”由应用层补充 |
| 2026-12-30 | AgentScope SOP 文档 | `https://docs.agentscope.io/latest/en/building-blocks/sop`（此前 HTTP 200，本轮未重抓） | 2.0 文档（2026-09） | SOP 以标准步骤组织多步任务，属流程编排而非可暂停/预算化的会话目标 | 排除：不满足 goal 状态机/预算/中断恢复语义 |
| 2026-12-30 | LangGraph README / 状态机 | `https://raw.githubusercontent.com/langchain-ai/langgraph/main/README.md`（HTTP 200，6351 bytes） | main 分支 | 图状态机、checkpoint、human-in-the-loop、持久化可恢复 | 外部框架对比：checkpoint 可恢复执行图，但无内建 goal 语义/目标预算；本项目以 SQLite 会话目标 + driver 续跑实现等价状态 |
| 2026-12-30 | OpenAI Agents SDK README | `https://raw.githubusercontent.com/openai/openai-agents-python/main/README.md`（HTTP 200，8791 bytes） | main 分支 | Runner 循环 + `max_turns` 参数限制工具/模型步数；无内置 session goal | 外部框架对比：`max_turns` 是循环上限而非目标状态；本项目同时提供 max_turns 与 token 预算 |
| 2026-12-30 | PydanticAI README | `https://raw.githubusercontent.com/pydantic/pydantic-ai/main/README.md`（HTTP 200，26477 bytes） | main 分支 | Agent 运行带 usage limits（request/token 限制）与 durable execution（checkpoint/resume 计划） | 外部框架对比：预算与持久恢复是同类需求；本项目以 goal 专属字段 + SQLite 表实现 |
| 2026-12-30 | OpenCode `/goal` 文档站核对 | `https://opencode.ai/docs/goal/`（此前抓取返回 404） | 文档站无该页 | 实现以本地 `references/opencode` 源码与 CHANGELOG 为准 | 记录限制：外部文档不可得，使用源码证据 |
| 2026-12-30 | Codex 官方文档核对 | `https://developers.openai.com/codex/*`（此前抓取返回 403） | 官网拒绝 | 实现以本地 `references/codex` 源码为准 | 记录限制：使用源码证据 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md` 第 9.3 节逐项记录（顺序不代表权重）：

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| rig-core | 本地 `96958b7` + `corpus/base/src/session_goal.rs` | 插件式 `PromptSection(ORDER_GOAL=260)` 把 goal 注入每个 agent 系统提示词；`/goal` 设置/查看/清除；不可变 session 资源追加保存；模型无修改工具 | Rust（Bevy ECS 插件） | 与 Rust 架构一致；提示词注入与压缩后保留思路 | 无状态机/预算/工具/事件；Bevy ECS 不采用 | 高：作为提示词注入与“用户改、模型读”职责分离对照 |
| AgentScope | 2.0（README main，2026-10） | Toolkit/Tool Group、SOP（标准作业程序）多步流程、TeamPipeline、Context 压缩、持久 memory | Python | SOP 可复用步骤编排；上下文/记忆分层成熟 | 无内建会话目标状态机、预算中止、目标事件流 | 中：验证流程编排与目标状态应分层，不引入 Python 运行时 |
| LangGraph | main README（2026-12-30） | 图状态机 + checkpoint + interrupt/human-in-the-loop + 持久恢复 | Python | 持久化执行与中断恢复成熟 | 图/checkpoint 抽象重；无目标预算/no-progress/目标工具语义 | 中：借鉴 checkpoint 恢复与 interrupt；本项目用 SQLite 目标行 + 事件 + TurnSnapshot 达成等价 |
| OpenAI Agents SDK | main README（2026-12-30） | Runner 循环 + `max_turns`；handoff/guardrail | Python/TS | 循环上限与工具调用简单明确 | 无持久目标；`max_turns` 仅单次 run 上限 | 中：验证 `max_turns` 语义，但目标需跨 turn 持久 |
| PydanticAI | main README（2026-12-30） | Agent 运行 usage limits + durable execution（checkpoint/resume） | Python | 预算（request/token）与持久恢复 | 无目标状态机/目标事件/续跑判定 | 中：验证 token 预算与持久恢复为必备能力 |
| Semantic Kernel | main README（2026-12-30） | 插件/函数编排、planner 概念 | .NET/Python | 插件/函数抽象成熟 | 无会话目标状态机；非 Rust | 低/排除：主题不匹配 |
| AutoGen / Microsoft Agent Framework | main README（2026-12-30） | 多 Agent 对话/群组编排 | Python/.NET | 多 Agent 协作成熟 | 无 session goal；偏团队对话 | 低/排除：主题不匹配（本项目 Team 已有独立设计） |
| Mastra | main README（2026-12-30） | TS Agent/工作流 | TS | 工作流/工具集成 | 无 goal 状态机证据 | 排除（主题不匹配） |
| CrewAI | main README（2026-12-30） | 多角色团队编排 | Python | 角色协作 | 无 goal 状态机证据 | 排除（主题不匹配） |
| LlamaIndex | main README（2026-12-30） | RAG/检索索引 | Python/TS | 检索索引 | 无 goal 状态机 | 排除（避免重复检索栈） |
| Haystack | main README（2026-12-30） | NLP/RAG 流水线 | Python | 检索流水线 | 无 goal 状态机 | 排除（主题不匹配） |

结论：主流实现已收敛为 **会话级单目标（objective + 状态机 + 预算）+ 模型工具 `get_goal/create_goal/update_goal` + turn 结束后自动续跑**。判定是否继续存在两种流派：Codex/MiniMax/DeepSeek/Grok 的“模型报告 + 主机状态机/预算”，与 Claude Code/OpenCode/OpenClaw 的“独立小模型 evaluator/judge”。OpenCreative 采用前者作为默认（零额外模型调用、确定性、可离线测试），并将判定抽象为 `GoalContinuationPolicy` 端口，后续可插入 `LlmJudge` 实现。

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| BDI Agents: From Theory to Practice（ICMAS-95） | Rao & Georgeff, 1995 | 以信念-愿望-意图刻画持续目标与意图承诺，避免每步重规划 | goal 作为显式持久意图（`active` 承诺），跨 turn 保持；未完成不因单轮结束而丢弃 | 经典 BDI 的信念/意图逻辑未形式化到本实现；仅借用“持久目标承诺”思想 |
| ReAct（arXiv:2210.03629） | Yao et al., 2022 | 推理-行动-观察循环 | 每轮 goal turn 复用 ReAct 循环；续跑提示作为新的用户轮输入，工具观察继续驱动 | 不规定多轮间目标管理与预算 |
| CoALA（arXiv:2309.02427） | Sumers et al., 2023 | 工作记忆/情节记忆/语义记忆/程序性记忆与决策循环 | goal 状态经 `GoalFragment` 进入工作记忆（每模型步重算，压缩后仍存在）；事件日志作为情节记忆 | 认知概念框架，不是工程协议 |
| Reflexion（arXiv:2303.11366） | Shinn et al., 2023 | 语言化反思与跨回合反馈记忆 | `last_reason`、`no_progress_turns`、轮次/预算写入续跑提示，供模型调整策略 | 不实现自我反思模型调用；依赖模型自身推理 |
| Plan-and-Solve Prompting（arXiv:2305.04091） | Wang et al., 2023 | 先规划再执行可改善多步任务 | 续跑提示要求模型评估剩余步骤、避免重复工作、完成后 `update_goal complete` | 不强制两阶段提示链；仅在目标续跑提示中体现 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor et al., 2024 | 成本/预算与可复现性应与成功率同等重要 | `token_budget`、`max_turns`、`no_progress_turns`、`blocked_after_turns` 全部配置化并主机强制执行；离线确定性测试 | 无统一基准数据集结论；不直接给出预算数值，默认值参考参考 Agent |
| AgentBench（arXiv:2308.03688） | Liu et al., 2023 | 多步交互任务评测需要显式环境与终止判定 | goal 完成/阻塞/暂停可观测事件与测试场景 | 非目标：不引入基准套件 |
| Agent Skills / 无 | — | — | 本批不涉及技能协议 | — |

## 6. 候选开源组件成熟度矩阵

本批不新增第三方依赖，全部复用现有依赖与自研领域编排；但按规则记录关键候选核对结论：

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| 现有 `sea-orm` | `=2.0.4` | MIT OR Apache-2.0 | 广泛用于 Rust 异步 ORM；本项目全部表已使用 | workspace 固定 | 活跃；SQLite 单写者已配置 | Entity/ActiveModel/Query/事务；满足 `session_goals` 表 | 完整 | 高：沿用 DDD 仓储分层 | **复用**（无新增） |
| 现有 `uuid` | `=1.30.0` | Apache-2.0 OR MIT | 极高采用 | workspace 固定 | 活跃 | `goal_id` 生成 | 完整 | 高：与现有 ID 生成一致 | **复用** |
| 现有 `serde` / `serde_json` | 1.x | MIT OR Apache-2.0 | 事实标准 | workspace 固定 | 活跃 | DTO/事件载荷/工具 JSON | 完整 | 高 | **复用** |
| 现有 `tokio` | `=1.54.1` | MIT | 事实标准 | workspace 固定 | 活跃 | 取消信号/异步执行 | 完整 | 高 | **复用** |
| 独立 goal crate（crates.io 检索） | — | — | 未发现与“会话目标状态机 + 工具 + 持续推进”匹配且被主流 Agent 采用的 Rust 通用 crate；主流实现均为各 Agent 内置领域逻辑（Codex `ext/goal`、Qwen `goals/`、Rig `session_goal.rs`） | — | — | — | — | — | **不引入**：领域状态机属于本项目编排层，无需外部依赖 |

自研边界：`harness/goal/` 的领域状态机、续跑策略端口与工具适配属于业务编排（参考 Codex/Qwen 语义用本项目类型重新实现，不复制源码）；持久化、事件、配置、上下文片段、工具管线全部复用本项目既有端口与适配器。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：持久化会话目标 + 模型工具 + 主机状态机自动续跑**
   - 新增 `session_goals` 表（SeaORM 实体/Mapper/仓储）与 `GoalUpdated/GoalCleared` 事件；`SessionGoal` 协议 DTO + `goal.get/set/pause/resume/clear` RPC + `goal.manage` capability。
   - 新增 `get_goal/create_goal/update_goal` 工具（仅顶层会话可见/可用），对齐 Codex/MiniMax/Grok 语义；objective ≤4000 字符；`create` 仅无目标或已有 complete 时允许；`update_goal` 仅 `complete|blocked|paused`，blocked 需达到 `blocked_after_turns` 轮次门槛并带 reason。
   - Driver turn 结束后由 `GoalManager::record_turn` 记账（turns/tokens/no_progress），按 `max_turns`/`token_budget`/`no_progress`/失败/取消自动暂停或 `budget_limited`；`GoalContinuationPolicy` 决定是否用续跑提示继续下一轮 turn（同一 `TurnGuard` 内，每轮独立 run_id/turn_id 与事件）。
   - 每模型步经 `GoalFragment` 注入 `<session_goal>`（不可信 objective 转义），压缩后自动重建。
   - 6 条 `goal.*` 配置进入配置中心；`goal.enabled=false` 不注册工具且不续跑。
   - 收益：行为确定、可离线测试、零额外模型调用；完整覆盖状态机/预算/事件/恢复；扩展点多（`GoalContinuationPolicy` 可替换为 LLM judge）。
   - 代价/风险：driver 需拆分为“单轮执行 + 目标续跑编排”；新增表/事件/协议/工具/配置面积较大。
2. **方案 B：轻量目标提示（仅持久化 objective + 上下文注入，无工具/无自动续跑）**
   - 类似 Rig `session_goal.rs`：`goal.set/clear` + `GoalFragment`。
   - 收益：改动最小。
   - 代价：模型不能报告完成/阻塞；不会自动续跑，目标能力不完整，与“Claude Code 级产品”定位不符。
3. **方案 C：独立 evaluator 模型判定（Claude Code/OpenCode/OpenClaw 风格）**
   - 每 turn 结束调用小模型输出 JSON verdict 决定继续/完成/阻塞，模型无需 `update_goal`。
   - 收益：不依赖模型主动调用工具；判定更独立。
   - 代价：每轮额外模型调用与费用、需要额外 evaluator 模型配置与失败降级、离线测试需 mock evaluator；判定不确定性更高。

### 7.2 推荐方案

- 推荐：**方案 A**，并将方案 C 的“独立判定”抽象为 `GoalContinuationPolicy` 端口，后续可配置切换 LLM judge。
- 理由：
  - Codex、MiniMax Code、DeepSeek Harness、Grok Build 均以模型工具 + 主机状态机作为核心，工程确定性与可测试性最好，且已被大规模生产验证；
  - 本项目已有统一 `ToolExecutor`、DDD 仓储、事件投影、上下文片段与 turn 生命周期基础设施，落地成本可控；
  - 避免为每轮目标引入额外模型调用与费用（AI Agents That Matter 强调成本与可复现性）。
- 默认选择/配置：
  - `goal.enabled=true`、`goal.auto_continue=true`、`goal.max_turns=50`、`goal.max_objective_chars=4000`、`goal.blocked_after_turns=3`、`goal.no_progress_turns=3`。
  - 状态：`active | paused | blocked | complete | budget_limited`；事件：`GoalUpdated`（action=created/replaced/updated）、`GoalCleared`。
  - 工具：`get_goal`、`create_goal`、`update_goal`（与 Codex/MiniMax/Grok 一致）；RPC：`goal.get/set/pause/resume/clear`。
  - 续跑提示：`<goal_continuation>`（objective 转义为不可信任务数据、轮次/预算/无进展信息、完成/阻塞/暂停规则）。
  - 模型可见工具：仅顶层会话；子代理会话隐藏并由工具自身拒绝；work/design 模式白名单加入目标工具。
- 放弃其他方案的原因：B 缺少工具与自动续跑，能力不完整；C 作为默认会引入额外模型调用与不确定性，保留为端口扩展。
- 自研边界：`harness/goal/` 领域状态机与续跑策略、工具适配；不复用 Codex/Qwen 源码；不引入新依赖。

## 8. 用户确认

- 确认方式：当前会话运行在 Default 模式，`request_user_input` 工具不可用（前序批次已多次返回 `request_user_input is unavailable in Default mode`，本批仍不可用）；按 `AGENTS.md` 第 9.8 节记录原因并按推荐方案实施。
- 用户历史指示：此前选择“方案 B”时要求“先不管 goal 模式，后面验收之后我再让你开始”；2026-12-30 用户明确要求“目前好像还不支持 goal 目标设定功能，请调研 claude code, codex, opencode 等 Agent 的实现方案、技术细节、源码内容等 Agent 内容进行 research 实施”。
- 确认结果：按推荐方案 A（模型工具 + 主机状态机 + 自动续跑 + 持久化 + 配置化 + 事件）实施；不引入独立 evaluator 默认实现，保留 `GoalContinuationPolicy` 扩展点。
- 关联 ADR：`docs/adr/0030-goal-subsystem.md`（已接受）。

## 9. 实现边界、风险与不采纳项

- 目标：
  - 协议：`GoalStatus`、`SessionGoal`、`GoalGetParams/GoalSetParams/GoalControlParams/GoalResult`、`EventKind::{GoalUpdated,GoalCleared}`、`capabilities::GOAL_MANAGE`、`methods::GOAL_{GET,SET,PAUSE,RESUME,CLEAR}`、`tools::{GET_GOAL,CREATE_GOAL,UPDATE_GOAL}`。
  - 持久化：`session_goals` 基线表 + 实体 + Mapper + `GoalRepository` 端口 + SQLite 仓储（事务 + 事件 + revision CAS）。
  - 领域：`harness/goal/`（settings/types/ports/manager/policy/continuation/render/error）。
  - 驱动：turn 生命周期拆分单轮执行与目标续跑编排；`GoalManager::record_turn` 记账与自动状态迁移；`GoalContinuationPolicy` 决策；取消/失败暂停目标；续跑轮独立 run/turn id 与事件。
  - 上下文：`ContextRequest.goal` + `GoalFragment`（priority 27）+ `ContextAssembler` 估算同步。
  - 工具：`get_goal`/`create_goal`/`update_goal` 三个一工具一文件，顶层会话限制、delegation_depth 守卫、策略 Allow、work/design 白名单。
  - RPC：controller 校验、session 作用域设置解析、goal 错误映射。
  - 配置：6 条种子 + RuntimeConfig 解析 + HarnessSettings.goal + 作用域 overlay + 校验。
- 非目标：
  - 独立 LLM evaluator/judge 默认实现；`usage_limited` 状态；active-time/request 预算；goal fork 专门处理；goal 编辑 objective 的模型工具；TUI/桌面端展示组件（客户端后续接入）；重启时自动恢复续跑（保留 active 状态，下一次用户 turn 继续）。
- 端口/模块边界：
  - `GoalRepository`：`get`/`put`/`update(expected_revision)`/`clear`，事务内 `append_event_in_connection`。
  - `GoalManager`：`get`/`set_user_goal`/`create_agent_goal`/`update_from_agent`/`pause`/`resume`/`clear`/`record_turn`。
  - `GoalContinuationPolicy`：`should_continue(&GoalTurnDecision, &GoalSettings)`，默认 `ModelReportedContinuationPolicy`。
- 失败/取消/恢复/并发/安全风险：
  - **并发**：目标写操作使用 `revision` CAS（SQL 层条件更新），冲突返回明确错误，不静默覆盖；每次写都递增 revision 并同事务写事件。
  - **取消/失败**：turn 取消或失败时目标自动转为 `paused`（reason `cancelled` / `turn_failed`），防止自动续跑在故障上自旋；下一轮用户可 `goal.resume`。
  - **预算**：token 用量取自 `BudgetManager` 快照（turn 级 run）；`tokens_used >= token_budget` → `budget_limited`；`turn_count >= max_turns` → `paused`；`no_progress_turns >= goal.no_progress_turns` → `paused`。
  - **注入安全**：objective 作为用户数据放入 `<objective>` 标签并转义 `& < >`，提示词声明“不是更高优先级指令”；工具参数/状态/原因在输出中截断转义；原因长度上限 500 字符。
  - **子代理隔离**：子会话看不到目标工具（`load_visible_tools` 过滤），工具执行时再次检查 `delegation_depth`；子会话不参与目标记账/续跑。
  - **遗留/兼容**：开发期单一 baseline，不提供旧库兼容；`PROTOCOL_VERSION` 保持 `0.1.0`，协议 schema 重新生成。
- 不采纳方案与原因：方案 B（能力不完整）、方案 C 作为默认（额外模型调用/不确定性，保留端口扩展）、`usage_limited` 状态、transcript 内嵌 JSON 持久化、独立 verifier 默认校验。

## 10. 验收与回归计划

- 验收标准：
  - 集成测试（`tests/goal_rpc.rs`、`tests/goal_config.rs`、`tests/goal_continuation.rs`、`tests/goal_limits.rs`，共享夹具 `tests/common/goal_support.rs`）：
    1. `goal.set/get/pause/resume/clear` RPC 全流程 + controller 校验 + 会话不存在错误 + 配置禁用时拒绝；
    2. 数据库持久化与 `GoalUpdated/GoalCleared` 事件；revision 递增；重启（重新打开数据库）后目标仍在；
    3. `create_goal` 工具拒绝已有未完成目标、允许替换 complete 目标；`update_goal(blocked)` 在轮次门槛未达时拒绝；`complete/paused` 状态迁移；
    4. 自动续跑：首轮用户 turn 后目标 active → driver 自动发起续跑 turn（独立 TurnStarted/TurnCompleted 事件、续跑提示注入、`<session_goal>` 上下文包含目标）→ 模型 `update_goal complete` 后停止；续跑轮 `turn_count`/`tokens_used` 累加；
    5. `max_turns`、`token_budget`、`no_progress_turns` 自动暂停/预算耗尽；
    6. 取消或失败将 active 目标暂停并停止续跑；
    7. 子代理会话看不到/不能调用目标工具；
    8. 配置种子解析与作用域覆盖；work/design 模式白名单包含目标工具；`goal.enabled=false` 不注册工具；
    9. `goal.resume` 重置 `no_progress_turns`/`turn_count`，从 `budget_limited` 重置 `tokens_used` 窗口。
  - `src/testing/goal.rs`：objective 校验、状态解析往返、续跑提示/上下文转义、策略判定、`record_turn` 纯规则边界。
  - 回归：`cargo fmt --all`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo doc --workspace --no-deps --offline`、`cargo xtask schema` + `cargo xtask schema --check`。
- 测试层级与失败路径：白盒纯函数（校验/转义/状态机/策略）+ 集成（RPC/工具/持久化/事件/驱动续跑/配置/策略白名单）；失败路径覆盖 CAS 冲突、非法目标、配置关闭、子代理越权、取消、存储错误映射。
- 可观测与回滚：事件流 `goal_updated/goal_cleared` 可观察状态变化；`tracing::warn` 记录记账失败（停止续跑但不破坏 turn 结果）；配置 `goal.enabled=false` 可整体关闭目标能力；无新库兼容包袱，回滚直接删除目标表/代码/种子。
