# 调研与决策：Agent Teams（s15 团队协作）

- 日期：2026-12-28
- 关联需求/设计：Harness 20 项清单 s15 Agent Teams；`docs/design/harness/10-多Agent编排与Team.md`（团队/消息/任务板）；`docs/design/harness/05-工具与执行系统.md`（工具管线）；`docs/design/harness/14-配置中心与执行环境.md`
- 关联规则：`AGENTS.md` 第 9、10、11 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`
- 状态：**方案 A 已实施、验收通过并提交推送（2026-12-28）**
- 调研结论（推荐方案 A）：
  1. 新增 `harness/team/` 领域模块：`TeamManager` 端口 + `DefaultTeamManager` + `TeamRuntime` + `TeamSettings`；SQLite 持久化 `teams` / `team_members` / `team_messages`（成员、角色、状态、邮箱、投递时间）。
  2. **团队以 lead 会话为根**：`spawn_teammate` 创建子会话（复用 `SessionRepository::create_subagent_session`，继承项目/cwd/controller，深度 +1），注册命名成员并启动多轮持久 teammate worker；worker 在完成一轮后进入 idle 等待邮箱消息，收到 `send_message` 后继续下一轮。
  3. **持久邮箱 + 投递语义**：消息先写入 SQLite 邮箱（pending）；发给 lead 的消息在 lead 空闲时自动注入 `<teammate-message>` harness 用户消息并开启 turn，lead 忙碌时保留 pending，等当前 turn 结束后再投递（`TurnRegistry::wait_idle`）；发给 teammate 的消息由 teammate worker 在下一轮开始前消费并注入；`check_inbox` 可显式拉取并消费 pending 消息；teammate 每轮结束自动把最终结果（`kind=result`）回传 lead。
  4. **共享任务板（s15 只共享，不引入认领）**：teammate 的 `task_*` 工具通过 `BoardScopedTaskRepository` 指向 lead 会话的任务板；teammate 可查看/创建/更新任务，但 owner/claim/revision/claim CAS 留待 s17 Autonomous Agents。
  5. **工具与配置**：`spawn_teammate`（Medium→Ask）、`send_message` / `check_inbox` / `team_list`（Low→Allow），归入 `tools/team/`；4 条配置 `team.enabled` / `team.max_members` / `team.max_model_calls` / `team.max_message_chars` 进入配置中心（配置总数 101）。
  6. **范围边界**：不含 s16 的结构化协议（shutdown/plan approval/permission 冒泡）、s17 的自动认领任务与 owner/claim、s18 的 worktree 隔离、跨进程/多实例消息总线、RPC/UI 管理端点；复用现有 SQLite/SeaORM、Tokio `watch`/`Notify`、`TurnRegistry`、`StateMachineAgentLoop`/`ReActAgent`，不新增第三方依赖。

## 1. 问题与约束

- 问题：s06 子代理是一次性任务，主代理无法与多个持久队友持续交换消息、共享任务板、按需唤醒；复杂工程任务需要 lead 拆分工作、队友各自拥有独立上下文并行工作并直接沟通，同时不能让中间工具输出污染 lead 上下文。
- 架构约束：`oc-core` 唯一组合根；工具必须经 `ToolRegistry`/`ToolExecutor`；Agent 循环只走 `StateMachineAgentLoop`/`ReActAgent`；SQLite 是唯一真相源，SeaORM + DDD 分层；禁止新增内部兼容别名；禁止 Bevy ECS；`oc-core` `#![forbid(unsafe_code)]`。
- 既有可复用能力：`s06` 子会话（`parent_session_id`/`delegation_depth`、controller 继承）、`s12` 会话任务板（`TaskRepository` + `task_*` 工具）、`TurnRegistry::try_start` 单活 turn、`StateMachineAgentLoop::run_injected_turn`、`Agent`/`ReActAgent`/`ScopedToolRegistry`、后台任务/文件/Web/记忆/技能/审批/预算管线。
- 关键不变量：每会话至多一个活动 turn；消息/事件只追加；审批绑定 session/epoch/过期；工具结果统一截断/Spill；配置进入数据库配置中心；开发期内部破坏性变更不保留旧兼容。

## 2. 本地参考 Agent 全量调研（`references/` 16 个项目）

快照日期：2026-12-28，提交号来自 `references/<project>` 的 `git rev-parse --short=12 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d3757`（提示词快照 `b805324127e6`） | 直接相关（文档/类型） | `references/system-prompts-leaks/Anthropic/claude-code/*`（Agent teams / SendMessage）；`references/claude-code/mods/types/claude-code.d.ts`（teammate/team/SendMessage/TeammateIdle/Inbox 类型，约 190-960、19650-19675、18253-18490 行） | 官方 Agent Teams 文档：lead + 独立上下文 teammates、直接互发消息、共享任务列表、idle 通知、permissions 冒泡；类型定义区分 `local_agent` / `in_process_teammate`，`AgentTeammateRecord`、`teammateId`、`name@team`、`SendMessage` session.send、TeammateIdle hook | 官方文档（2026-12-28 访问）+ 类型快照；无可直接复用源码 | **采用**：lead/teammate 模型、独立上下文、消息总线、共享任务板、idle 语义、命名与审计字段；**不采用**：tmux/iTerm pane 后端、实验特性开关、云端/多用户协作语义 |
| openclaude | `02223d95c6c8` | 直接相关（最完整源码） | `src/utils/teammateMailbox.ts`（inbox 文件、lock、15 种消息类型、idle/plan/shutdown/permission）；`src/utils/swarm/{inProcessRunner,spawnInProcess,teamHelpers,teammatePromptAddendum,permissionSync}.ts`；`src/tools/{TeamCreateTool,TeamDeleteTool,SendMessageTool}` | 每成员一个 JSON inbox（文件锁，read→append→write）；in-process runner 循环：运行 turn → idle 通知 → 等待新消息/关机；`<teammate-message from="...">`；TeamCreate/TeamDelete；permission 冒泡轮询 500ms；团队配置文件 `~/.openclaude/teams/{team}/config.json` | TypeScript/Bun；Zod；proper-lockfile；大量单测（mailbox/runner/permission） | **采用**：持久队友循环、邮箱 + 消息帧、lead 自动唤醒、角色/成员注册、结果/idle 语义、成员发现、tool 白名单（禁止 teammate 再创建 teammate）；**不采用**：文件 inbox/文件锁（本项目 SQLite 唯一真相源）、tmux/iTerm pane、500ms polling、permission/plan/shutdown 协议（留 s16） |
| deepseek-harness | `e018ed8b99ec` | 直接相关 | `packages/team/agent-team/src/{types,index,task-board,projection,journal}.ts`、`packages/team/tool-agent-team/src/index.ts`、`packages/team/agent-team/README.md`、`packages/subagent/subagent/src/*` | Team 由 root Session 隐式拥有；`TeamTaskView`（revision/owner/blockedBy/writeScopes）；CAS 任务变更 `expectedRevision`；durable log + projection；子代理 inbox/消息与根树；工具 `team_task_create/list/get/update`；Task 变更不自动唤醒 agent | TypeScript/Cordis；严格单测（persistence/projection/task-board） | **采用**：root/team 归属、成员 Session 即身份、共享任务板、消息投递与任务分离、写范围仅提示（不锁）；**不采用**：完整 CAS 任务认领/owner/reassign/delete（s17）、事件投影日志、Cordis 服务框架 |
| opencode | `b12e47f12dbd` | 直接相关（消息/队列语义） | `packages/core/src/session/inbox.ts`、`packages/core/src/session/background.ts`、`packages/core/src/session/sql.ts`（`SessionInboxTable`）、`packages/core/src/bus.ts` | SQLite `session_inbox` 待处理表；`enqueue/promote/cancel` 事件；keyed mutex 串行 per-session；`steer` vs `queue` 投递模式；doorbell（commit 时唤醒 session）；compaction/move control 优先于 prompt；pending 行被 promote 后删除 | TypeScript/Effect；SQLite/Drizzle；大量单测 | **采用**：SQLite durable inbox、原子消费、按会话串行、唤醒语义、控制消息优先思想；**不采用**：Effect 运行时、事件溯源投影、steer/queue 双模式（s15 仅 queue；后续可扩展）、compaction/move control（留后续） |
| codex | `c38deaad7415` | 直接相关 | `codex-rs/core/src/tools/handlers/multi_agents_spec.rs`（`spawn_agent`/`send_message`/`followup_task`/`wait_agent`/`list_agents`/`close_agent`）、`handlers/multi_agents/spawn.rs`、`multi_agents_common.rs`、`config/mod.rs`（`DEFAULT_AGENT_MAX_DEPTH=1`） | 受控多代理：spawn 返回 agent id/name；send_message/resume/followup 续聊；wait 有界超时；list/close/interrupt；深度限制；每个 agent 独立 thread/session；工具参数校验与错误码 | Rust/Tokio；工具单测齐全 | **采用**：命名 agent、send_message 续聊、有界 wait、深度限制、独立 session/状态机；**不采用**：多控制工具面（close/interrupt/stop）、fork_context、模型覆盖、多 agent v1/v2 双协议 |
| rig | `96958b725c2c` | 直接相关（概念） | `plugins/rig-basics/src/subagents.rs`、`subagents/{spawn,tools,lifecycle,fallback}.rs`、`subagents/tests/protocol.rs` | Bevy ECS 插件式 subagents：`task`/`message`/`wait`、SpawnSubagent effect、role/ spawned_by、等待报告、父级停止级联、子代理模型/工具/cwd/system_prompt 配置 | Rust + Bevy ECS/rig-harness | **采用**：task/message/wait 语义、父级取消级联、报告结构；**不采用**实现（AGENTS 禁止 Bevy ECS），也不引入其运行时 |
| grok-build | `2bdd1d6a6369` | 相关 | `crates/common/xai-tool-types/src/task.rs`、`crates/codegen/xai-grok-tools/src/implementations/grok_build/scheduler/*`、`crates/common/xai-computer-hub-sdk/src/{demux,server,notification}.rs` | 子代理 task 工具（prompt/description/subagent_type/run_in_background/isolation/resume_from），`get_task_output/wait_tasks/kill_task`；session inbox 有界 mpsc（`SESSION_INBOX_BUFFER=64`）与 overload 拒绝；通知帧 | Rust/Tokio；单测 | **采用**：有界 inbox/背压、wait/cancel、命名任务；**不采用**：worktree isolation（s18）、resume_from、任务输出轮询模式 |
| minimax-code | `83d6ef829e74` | 相关（UI/状态/团队计划） | `packages/tui/src/tui/agent-team/*`、`packages/tui/test/unit/tui-delegation-flow.test.ts`、`packages/agent-modules/system-reminder/src/{types,blocks,providers}.ts`、`packages/local-runtime-v2/src/services.ts`（`hasPriorityMailboxWork`） | Agent Team 状态投影（active/total/终态移除）、统一 `/tasks` 中心、`team plan` producer-vs-verifier 工作流、team memory index、pending mailbox work 优先检查；delegation snapshot 幂等恢复 | TypeScript；Vitest 大量 UI/状态测试 | **采用**：成员状态投影（idle/running/terminal）、团队 roster、消息优先调度、结果可审计；**不采用**：producer-vs-verifier team plan（s16/后续）、UI 面板（客户端阶段）、优先级 mailbox 复杂策略 |
| qwen-code | `b41dd7011df8` | 低/不相关 | `packages/worker-gateway/src/*`（worker 运行时网关）、`packages/cli/src/worker/*`；全仓检索无 team mailbox/teammate 工具 | Worker gateway/worker runtime 隔离，非团队消息总线 | TypeScript | 已检查排除：无 Agent Teams/邮箱实现；worker 网关不属于本地单进程团队范围 |
| gemini-cli | `65067659da4d` | 低/相关（子代理） | `packages/core/src/agents/{agent-tool,local-invocation,local-executor,types}.ts` | `invoke_agent`/`delegate_to_agent`、本地/远程子代理会话、子代理独立 messageBus（工具调用事件 bus，不是团队邮箱） | TypeScript | 已检查排除：只有委派/子代理，无持久 teammate/团队邮箱 |
| aider | `5dc9490bb35f` | 不相关 | 全仓检索无 team/teammate/mailbox | — | Python | 已检查排除 |
| cline | `9989d14323e8` | 低/相关（任务链） | `apps/vscode/src/core/controller/task/newTask.ts`、`apps/vscode/src/shared/tools.ts`（`new_task`） | 任务链（Boomerang）创建子任务并回传摘要，无持久团队邮箱 | TypeScript | 已检查排除：任务链不是多 Agent 消息总线 |
| openhands | `d013c64a6b05` | 低/相关（委派） | `src/types/agent-server/core/base/action.ts`（`TaskAction`）、`observation.ts`（`TaskObservation`）、`docs/architecture.md` | 委派 action/observation（task_id/subagent/status），Automation Server 独立服务 | TypeScript/Python | 已检查排除：无本地团队邮箱；仅可借鉴 task_id/status 审计字段 |
| crush | `815e0190c71d` | 低/相关（子代理） | `internal/agent/agent_dispatch.go`、`internal/agent/agent_tool.go`、`internal/acp/tools.go` | 后台子代理状态机、只读子代理、ACP 展示；无 team mailbox | Go | 已检查排除：无持久多轮队友/团队消息 |
| goose | `bdaead165409` | 低/相关（远程委派） | `crates/goose/src/agents/subagent_execution_tool/*`、`crates/goose-roaming/README.md`、`crates/goose-cli/src/commands/roam_client.rs` | 批量子代理执行/状态统计；`roam delegate` 远程一次性委派（ACP） | Rust | 已检查排除：无本地团队成员/邮箱；远程 delegate 与本地团队范围不同 |
| pi | `a6f957f279b5` | 不相关 | 全仓检索无 team/teammate/mailbox；仅有扩展/脚本 | — | TypeScript | 已检查排除 |
| system-prompts-leaks | `b805324127e6` | 参考语料 | Claude Code 提示词快照中的 Agent teams/SendMessage/teammate 说明 | 团队协作的模型侧约定与工具文案 | Prompt 快照 | 仅作提示词与工具文案参考，不作为运行时源码证据 |

> 覆盖结论：16 个本地项目中，OpenClaude/DeepSeek/OpenCode 提供最直接的团队/邮箱/任务板源码；Codex/Rig/Grok 提供命名 agent、消息与等待/取消语义；其余项目无团队邮箱能力或仅远程一次性委派，已逐项排除。

## 3. 网络检索记录（2026-12-28）

| 检索目标 | 方式 / URL | 版本/提交/日期 | 关键结论 | 用于决策 |
|---|---|---|---|---|
| 内置 web_search | 工具调用 | — | Provider 鉴权/额度不可用（`PROVIDER_AUTH_ERROR`） | 改用 `curl`/`Invoke-WebRequest` 直接检索官方文档、GitHub API、crates.io、arXiv |
| Claude Code Agent Teams 官方文档 | `https://code.claude.com/docs/en/agent-teams`（`curl.exe` 抓取成功） | 页面 2026-12-28 访问；docs 导航 | lead + 独立上下文 teammates；可直接互发消息；共享任务列表（Task 工具）；实验特性（默认关闭）；成本显著高于单会话；权限冒泡与最佳实践；限制涉及 session 恢复/任务协调/shutdown | 采用 lead/teammate 独立上下文、消息总线、共享任务板、成本/成员上限；不采用 tmux pane 与云端/实验语义 |
| AgentScope Agent Team 文档 | `https://docs.agentscope.io/latest/en/deploy/agent-team` | AgentScope 2.0.14dev；GitHub head `4f8990a60f23`（2026-12-28） | Leader 通过 `TeamCreate`/`AgentCreate`/`TeamSay`/`TeamDelete` 管理；Worker 是独立 Session（独立状态/工作区/事件流）；消息经 message bus 进入 recipient inbox 并以 HintBlock `<team-message from="...">` 注入，wakeup dispatcher 驱动下一 reasoning step；Redis-backed 支持分布式 | 采用“session 即成员”、命名成员、消息帧 `<teammate-message>`、inbox+wakeup、lead 专属管理；本地单进程用 SQLite 替代 Redis |
| AgentScope TeamPipeline 文档 | `https://docs.agentscope.io/latest/en/building-blocks/pipeline/team` | AgentScope 2.0.14dev；2026-12-28 | TeamPipeline 只固定“谁可被分配/结果回 lead”，成员不同轮次并发、同成员串行；只回最终结果；成员不直接互谈；每成员 HITL 可路由 | 采用“结果只回 lead/独立上下文/同成员串行”语义；s15 进一步允许成员互发消息（Agent Team 模式） |
| OpenAI Agents SDK 多代理文档 | `https://openai.github.io/openai-agents-python/multi_agent/` | GitHub head `d5880694c1e9`（2026-12-28），stars 31,624，MIT | 两种核心模式：Agents as tools（manager 保留控制权并汇总）与 Handoffs（控制权转移）；LLM 决策 vs 代码编排 | 采用 agents-as-tools 的“结果回 lead”与明确角色分工；不采用 handoff 控制权转移（与本地团队/持久会话模型不同） |
| LangGraph 多代理文档 | `https://docs.langchain.com/oss/python/langgraph/multi-agent` | GitHub head `b792412387b6`（2026-12-26），stars 46,906，MIT | 多代理模式：Subagents/Handoffs/Skills/Router/Custom workflow；核心是 context engineering（每个 agent 只看到合适数据）；单 agent 往往足够 | 采用“独立上下文 + 明确路由/共享任务”思路；不采用图编排/checkpointer 替代本地 Session/AgentRun |
| CrewAI Crews 文档 | `https://docs.crewai.com/en/concepts/crews` | 文档 v1.15.56；GitHub head `7122963e4f05`（2026-12-27），stars 62,336，MIT | Crew = agents + tasks + process（sequential/hierarchical）；manager_llm/manager_agent；max_rpm、memory、step/task callbacks；角色化任务协作 | 采用角色/任务/成员上限/成本约束；不采用顺序/层级流程作为唯一协调方式（需持久邮箱与按需唤醒） |
| PydanticAI 多代理文档 | `https://ai.pydantic.dev/multi-agent-applications/` | GitHub head `b5424bc19479`（2026-12-28），stars 21,985，MIT | 子代理/peers/delegation/程序化交接等模式；强调按需委派、控制上下文 | 采用“把 teammate 当作可寻址 peer + 受控委派”思路；不采用其 Python 运行时 |
| Microsoft Agent Framework 概览 | `https://learn.microsoft.com/en-us/agent-framework/overview/agent-framework-overview` | GitHub head `e643cf85e1fe`（2026-12-26），stars 527，MIT | Agents + Workflows（功能/图编排）+ Agent session（状态管理）+ 中间件/观测；多语言（.NET/Python/Go） | 采用 session/状态/显式工作流思想；不采用其图/函数工作流框架 |
| Mastra Workflows / 官方文档 | `https://mastra.ai/docs/workflows/overview` | GitHub head `8225f288001c`（2026-12-28），stars 30,401 | Workflows 显式步骤/状态/暂停恢复/HITL/观测；Subagents 页面作为导航项 | 参考显式状态与暂停/恢复/观测；本批不引入其运行时 |
| crates.io 候选元数据 | `https://crates.io/api/v1/crates/{tokio,ractor,kameo,actix,async-channel,flume,sqlx,sea-orm,dashmap}` | 2026-12-28 查询 | `tokio 1.55.1`（MIT，14.19 亿下载）、`sqlx 0.9.1`（MIT/Apache-2.0）、`sea-orm 2.0.4`（MIT/Apache-2.0）、`async-channel 2.5.0`、`flume 0.12.0`、`ractor 0.16.6`、`kameo 0.22.2`、`actix 0.13.6`、`dashmap 6.2.1` | 见 §6 组件矩阵 |
| OpenAI Codex 官方文档 | `https://developers.openai.com/codex/multi-agent/` | 2026-12-28 访问 | 返回 `Forbidden`（区域/网关限制） | 改用本地 `references/codex` 源码核对（§2） |
| 理论/论文核对 | arXiv API `http://export.arxiv.org/api/query?id_list=...` | 2026-12-28 查询 | 验证 7 篇论文标题/日期：CoALA `2309.02427`、AI Agents That Matter `2407.01502`、Why Do Multi-Agent LLM Systems Fail? `2503.13657`、AgentScope `2402.14034`、MetaGPT `2308.00352`、ChatDev `2307.07924`、AutoGen `2308.08155` | §5 理论映射 |

## 4. 外部 Agent 框架对比

| 框架 | 团队/多代理抽象 | 通信机制 | 任务/状态 | 对本项目启示 / 不采纳 |
|---|---|---|---|---|
| AgentScope | Agent Team（TeamCreate/AgentCreate/TeamSay/TeamDelete）+ TeamPipeline | message bus → recipient inbox → wakeup dispatcher；HintBlock `<team-message from="…">` | 成员即 Session（独立状态/工作区/事件流）；TeamRecord 成员表；可自定义 SubAgentTemplate | 最接近目标模型：采用 session 即成员、命名、消息帧、inbox+wakeup、lead 管理；本地用 SQLite 替代 Redis |
| OpenAI Agents SDK | manager + specialists（agents-as-tools）或 handoff | 工具调用/控制权转移，无共享邮箱 | 运行在单 run 上下文；sessions 持久化对话 | 采用“专家结果回 lead”的委派边界；不采用 handoff 控制权转移作为团队成员模型 |
| LangGraph | 图/子图、Subagents/Handoffs/Router | 图边传递状态/消息；checkpointer | 显式图状态与持久化检查点 | 采用 context engineering 与显式路由；不引入图运行时 |
| CrewAI | Crew（agents + tasks + process） | 顺序/层级任务分配；manager_llm | 角色、任务、max_rpm、memory、回调 | 采用角色与成本/成员上限；不采用固定顺序/层级流程替代消息驱动 |
| PydanticAI | sub-agents / peers / delegation | 工具委派与消息历史 | 类型化 agent/run 上下文 | 采用 peer 可寻址、受控委派；不采用 Python 运行时 |
| Microsoft Agent Framework | Agents + Workflows + AgentSession | 工作流边/消息；context providers | session 状态、中间件、观测 | 采用 session/中间件/观测边界；不引入图工作流框架 |
| Mastra | Workflows + Subagents | 显式步骤/状态、human-in-the-loop | 状态机/快照/观测 | 参考状态/暂停/观测，不引入其运行时 |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 语言 Agent 可分解为工作/情景/语义/程序记忆与模块化动作空间 | teammate 拥有独立 Session/上下文/记忆/技能/压缩；团队邮箱与任务板构成共享外部状态；每个成员仍是 ReActAgent | 认知架构抽象不提供工程并发/消息协议实现 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | 多代理与复杂框架会显著增加 token 成本，必须以成本-正确率评估 | 默认 `team.max_members=8`、单轮模型调用 `team.max_model_calls=16`、消息字符上限；teammate 只有 lead 显式 `spawn_teammate` 才创建；不自动招募 | 不提供具体成员上限/预算值，由本项目配置裁剪 |
| Why Do Multi-Agent LLM Systems Fail?（arXiv:2503.13657） | Cemri 等，2025 | 多代理失败主要来自规格不清、成员间错位、验证不足、协调/终止问题 | 显式成员 name/role、结构化 `<teammate-message>`、`kind=message/result`、lead 汇总与收件箱去重、忙碌队列、状态可审计；限制广播与递归 | 系 taxonomy/评测，不给出直接架构 API |
| MetaGPT（arXiv:2308.00352） | Hong 等，2023 | 角色化 SOP 与结构化通信可提升协作产出 | 角色化 teammate 系统提示、明确“结果回 lead/通过 send_message 通信”、共享任务板 | 其 waterfall SOP/文档流水线不适用本地通用 Agent |
| ChatDev（arXiv:2307.07924） | Qian 等，2023 | 多角色对话与阶段化协作用于软件开发 | 角色分工、lead/worker 结构、消息记录可审计 | 固定双角色对话流程不采用 |
| AutoGen（arXiv:2308.08155） | Wu 等，2023 | 可对话 Agent 通过统一消息协议协作 | 消息信封（sender/recipient/kind/content/time）与持久邮箱；消息与执行解耦 | 不采用其对话组/运行时 |
| AgentScope（arXiv:2402.14034） | Gao 等，2024 | 面向多 Agent 的平台化消息/会话/容错与并行 | 成员即 Session、消息总线+inbox+wakeup、lead 管理、每成员独立事件流 | 不引入 Python/Redis 分布式运行时 |
| Agent Skills/本地团队官方文档（Claude Code Agent Teams，2026-12-28 访问） | Anthropic | 团队用于并行探索/跨模块协作；成本高；成员独立上下文、直接通信、共享任务列表；存在协调/恢复/shutdown 限制 | 成员上限/消息上限、共享任务板、busy 延迟投递、可审计成员状态；将 shutdown/plan/permission 协议留待 s16 | 实验性云端/tmux 行为不照搬 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| SQLite + SeaORM 2（现有 DDD 仓储） | `sea-orm 2.0.4` / workspace `sqlx 0.9.1` | MIT OR Apache-2.0 | crates.io 3,300 万/2.31 亿总下载；本项目全量持久化主路径 | 2026-09-27 / 2026-11-18 | 活跃维护；无新增依赖 | 事务、CAS 更新、索引、外键、单写者 | 官方完整；本项目已有契约测试 | **最高**：直接承载 teams/members/messages，符合 SQLite 唯一真相源 | **采用**（不新增依赖） |
| Tokio `watch`/`Notify` + `TurnRegistry` | `tokio 1.55.1`（workspace 已用） | MIT | crates.io 14.19 亿总下载 | 2026-12-27 | 活跃；Tokio 生态标准 | 异步唤醒、取消、单活 turn 守卫 | 官方完整；现有 s06 已用 | **最高**：无需新 actor/消息框架 | **采用**（不新增依赖） |
| 文件系统 JSON inbox（OpenClaude/Claude Code 形态） | 参考实现 `02223d95c6c8` | 参考代码 | 生产 Agent 使用 | 2026-12 | 需 proper-lockfile 等跨进程锁；Windows/Unix 路径与权限差异 | 人类可读、跨进程共享；无事务/查询/级联 | 有单测，但无 SQLite 一致性 | 与“SQLite 唯一真相源、SeaORM DDD、审计查询”冲突 | **不采用**（吸收邮箱/锁/投递语义） |
| 内存通道（`tokio::mpsc`/`broadcast`、`async-channel`/`flume`） | `async-channel 2.5.0`、`flume 0.12.0` | MIT/Apache-2.0 | 高下载 | 2025-07/2025-12 | 活跃 | 进程内低延迟队列；重启丢失、无持久审计、背压需自管 | 完整 | 只能做 wake 信号，不能做消息真相源 | **仅作为唤醒实现参考，不用于存储** |
| Actor 框架（`ractor`/`kameo`/`actix`） | `ractor 0.16.6`、`kameo 0.22.2`、`actix 0.13.6` | MIT / MIT OR Apache-2.0 | 下载量高但引入独立运行时 | 2026-11/2026-07/2026-12 | 活跃 | actor 生命周期/监督/消息；仍不提供 SQLite 持久化与团队语义 | 完整 | 多一套运行时与并发模型，和现有 Tokio+StateMachineAgentLoop 重复 | **不采用** |
| Redis/消息中间件（AgentScope 分布式消息总线） | AgentScope 2.0.14dev | Apache-2.0 | AgentScope 38,108 stars | 2026-12-28 | 活跃 | 跨进程/跨节点 inbox+wakeup | 完整 | 本地单用户单进程增加外部服务与运维成本 | **不采用**（保留未来多进程扩展边界） |
| 通用消息总线/队列 crate（如 MQTT/NATS 客户端） | 未选具体版本 | — | — | — | — | 需要 broker 与协议栈 | — | 与本地 SQLite 单写者/离线优先冲突 | **不采用** |

> 结论：本模块不新增第三方依赖。持久真相源使用现有 SQLite/SeaORM；唤醒使用 Tokio `watch`/`Notify`；Agent 运行复用 `ReActAgent`/`StateMachineAgentLoop`；任务板复用现有 `TaskRepository` 并通过 board-scope 适配器共享。自研范围仅限团队领域编排（成员/邮箱/投递状态机、worker 生命周期与 prompt/白名单适配），不重复实现通用消息中间件或 Agent 循环。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：SQLite 持久团队 + 持久队友 worker + 共享任务板**
   - 领域：`harness/team/{mod,types,error,settings,ports,runtime,message,prompt,manager,worker,delivery,task_scope,tool_scope}.rs`；`TeamManager` 端口 + `DefaultTeamManager`；成员状态机 `running/idle/failed/cancelled`。
   - 存储：`teams`（lead_session_id 主键）、`team_members`（session_id 主键、team_id、name 唯一、role、status）、`team_messages`（id、team_id、sender/recipient、kind、content、created_at_ms、delivered_at_ms）；SeaORM 实体/Mapper/`TeamRepository`/SQLite 仓储/baseline。
   - 运行：`spawn_teammate` 创建子会话（复用 `create_subagent_session`）并启动多轮 worker；worker 首轮执行初始 prompt，之后 idle 等待 `send_message` 唤醒；每轮结束自动把最终答复作为 `kind=result` 回传 lead；lead 忙碌时消息保持 pending，通过 `TurnRegistry::wait_idle` 在当前 turn 结束后自动注入 `<teammate-message>` 并运行 injected turn；teammate 通过 `check_inbox` 可显式消费 pending 消息。
   - 工具：`spawn_teammate`（`name`/`role`/`prompt`，Medium→Ask）、`send_message`（`to`/`content`，支持 `lead`/成员名/`*`，Low→Allow）、`check_inbox`（Low→Allow）、`team_list`（Low→Allow）。
   - 共享任务板：teammate 的 `task_*` 工具经 `BoardScopedTaskRepository` 绑定到 lead 会话任务板；本批不改变任务 schema/owner/claim（s17）。
   - 配置（4 条）：`team.enabled=true`、`team.max_members=8`（1..=16）、`team.max_model_calls=16`（1..=64）、`team.max_message_chars=16000`（256..=65536）。
   - 归属/隔离：仅顶层会话可创建团队；teammate 不可再 `spawn_teammate`/`subagent`/`cron_create`，但保留文件/检索/命令/Web/记忆/技能/后台/任务/团队消息工具；同一工作区共享文件系统（worktree 隔离留 s18）。
2. **方案 B：文件系统 JSON inbox + 进程/线程 teammate（OpenClaude/CC 形态）**
   - 直观、可跨进程观察；但违反 SQLite 唯一真相源，需要文件锁/Windows 兼容/损坏恢复/查询审计，且与现有 Session/Message/Task 仓储割裂。**不推荐**。
3. **方案 C：内存 channel 邮箱（无持久化）**
   - 实现小、延迟低；重启丢失、无审计、无法恢复 pending、并发/背压需自建。**不推荐**。
4. **方案 D：一次性实现完整团队协议平台**
   - 同时加入 shutdown/plan approval/permission 冒泡 + 自动认领 + worktree 隔离 + RPC/UI；覆盖 s16/s17/s18，范围 2-3 倍且依赖未定协议/权限模型。**不推荐**，留后续独立批次。

### 7.2 推荐方案

- **推荐：方案 A**。
- 理由：覆盖 Claude Code/OpenClaude/DeepSeek/AgentScope 验证的核心模型（lead+独立 teammate 会话、持久邮箱、消息唤醒、共享任务板、角色/成员上限），直接复用现有 Session/Task/TurnRegistry/AgentLoop/SQLite 基础设施；不新增依赖；范围可控、可完整测试；为 s16 协议、s17 自治认领、s18 worktree 留出扩展点。
- 默认选择：`team.enabled=true`、`max_members=8`、`max_model_calls=16`、`max_message_chars=16000`；teammate 每轮模型预算取 `min(agent.max_model_calls, team.max_model_calls)`。
- 不采纳项：文件 inbox（B）、纯内存（C）、完整协议/自治/worktree/RPC（D）、actor/消息中间件新依赖、teammate 递归创建、teammate 直接访问 cron。
- 自研边界：团队领域状态机、成员/消息仓储适配、worker 循环、投递/唤醒、prompt 与工具白名单适配；不重写循环、存储、审批、沙箱、任务板、消息持久化基础设施。

## 8. 用户确认

- 确认方式：用户在本轮直接指示“继续下一项，但是我验收之后再commit push”；沿用此前确认过的流程，本轮先完成调研、实施与全量验证，待验收后再 `add commit push`。
- 选项工具记录：尝试使用选项式 ask-user-question（`request_user_input`），在 Default 模式下不可用（`request_user_input is unavailable in Default mode`）；按 `docs/rules/reference-research.md` 记录原因，按推荐方案 A 实施，并保留本文件供事后审计与调整。
- 确认结果：**按推荐方案 A 实施；用户已验收通过并要求 commit push（2026-12-28）**。实施与验证记录见 §11。
- 关联 ADR/RFC：实施完成后新增 `docs/adr/0007-agent-teams.md`（团队身份/成员/邮箱/投递/worker/共享任务板/配置边界）。

## 9. 实现边界、风险与不采纳项

- 目标：持久团队与成员；SQLite 邮箱与投递状态；持久多轮 teammate worker（idle 等待/唤醒）；lead 自动投递与忙碌队列；`spawn_teammate`/`send_message`/`check_inbox`/`team_list`；共享 lead 任务板；4 条配置；完整白盒/仓储/端到端/失败/取消/恢复测试；文档与 ADR 同步。
- 非目标（本批）：shutdown/plan approval/permission 冒泡等结构化协议（s16）；任务 owner/claim/revision/自动认领（s17）；worktree 隔离（s18）；RPC/UI/多用户/Redis 多进程租约；fork 上下文与续聊（s06 后续）；teammate 递归创建子团队；跨进程持久 worker 恢复（当前 worker 为进程内任务，重启后成员显示非活跃、不自动重放）。
- 关键风险与缓解：
  1. **投递竞态**：`team_messages` 通过 `delivered_at_ms IS NULL` + 事务内批量 claim 防止重复消费；`TurnRegistry::try_start`/`wait_idle` 防止 lead 并发 turn；teammate 每会话单 worker + 单活 turn。
  2. **忙碌 lead**：消息保持 pending，不中途打断；`wait_idle` 后自动投递；若模型在活动 turn 内调用 `check_inbox`，工具可显式消费 pending，避免重复投递。
  3. **进程崩溃/重启**：成员/消息/已投递状态在 SQLite 持久化；进程内 worker 未恢复时成员状态视为非活跃，重启后不伪造完成；后续可加租约/恢复 worker（s16/后续）。
  4. **成本**：lead 显式 spawn；`team.max_members`、`team.max_model_calls`、`team.max_message_chars`、每轮 Agent 预算；广播按成员线性发送并受成员上限约束。
  5. **权限**：teammate 每轮仍走完整 `ToolExecutor`（策略/审批/执行环境/结果治理）；共享 lead controller 归属；审批镜像/权限冒泡不在本批（s16），当前审批在 teammate 会话事件流由客户端按会话订阅。
  6. **文件冲突**：teammate 共享 lead cwd（与 AgentScope TeamPipeline 共享 workspace 一致）；prompt 提示写范围协商，不提供文件锁；worktree 隔离留 s18。
  7. **递归/嵌套**：仅顶层会话可 spawn；teammate 工具白名单移除 `spawn_teammate`/`subagent*`；`SubagentManager` 仍对子代理过滤团队工具。

## 10. 验收与回归计划

- 验收标准：
  1. 领域/仓储：`teams`/`team_members`/`team_messages` baseline、实体、Mapper、`TeamRepository` 契约；lead/成员身份解析；名称唯一；成员上限；消息批量入队；pending 批量 claim 原子且只消费一次；投递时间与状态持久化；重启（重开数据库）后成员/消息可读。
  2. 运行：`spawn_teammate` 创建子会话与成员并启动 worker；首轮 prompt 运行、最终答复以 `kind=result` 自动回传 lead；lead 空闲时自动注入 `<teammate-message>` 并运行回复 turn；teammate 完成后进入 idle；`send_message` 唤醒 idle teammate 并执行下一轮（多轮持久上下文）；teammate 之间互发消息；广播；忙碌 lead 消息延迟到 turn 结束投递；`check_inbox` 显式消费 pending。
  3. 共享任务板：teammate 的 `task_create`/`task_list` 等指向 lead 任务板；lead 可见 teammate 创建的任务；teammate 自己的会话不产生孤立任务板。
  4. 约束与错误：非顶层会话不能 spawn；禁止保留名/非法名/重名/超出成员上限；无权/未知收件人/给自己发消息/向非活跃成员发消息被拒绝；teammate 提供商请求工具列表不含 `spawn_teammate`/`subagent*`/`cron*`，包含 `send_message`/`check_inbox`/`team_list`/`task_*`；`shutdown_team` 取消 worker 并更新成员状态，停止后发消息被拒绝。
  5. 工具与装配：`Harness::new` 在 `team.enabled=true` 注册 4 个团队工具，禁用时不注册；默认策略 `spawn_teammate` Ask、其余 Allow；工具 schema 校验；`team_list` 输出 lead/members/status/role。
  6. 配置与文档：4 条 `team.*` 配置种子进入 baseline 并由 `RuntimeConfig` 解析（总数 101）；研究记录、ADR-0007、设计文档（05/10/12/14/README）与实证清单同步；`cargo xtask schema --check` 通过（无 schema 变更）。
- 测试层级：白盒 `src/testing/team.rs`（配置/名称/消息帧/白名单/错误映射）；集成 `tests/team_persistence.rs`（仓储契约）；`tests/team_runtime.rs`（teammate 多轮/消息/忙碌 lead/任务板共享/关闭）；`tests/team_tools.rs`（装配/策略/参数/隔离/优先级）；复用 `tests/common/team_support.rs`。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`cargo doc --workspace --no-deps`。提交与推送在用户验收之后执行。

## 11. 实施与验证结果（2026-12-28，已验收）

### 11.1 实施清单

- 领域与运行时：`crates/oc-core/src/harness/team/`（`manager.rs`、`recipients.rs`、`worker.rs`、`delivery.rs`、`message.rs`、`prompt.rs`、`task_scope.rs`、`tool_scope.rs`、`validation.rs`、`types.rs`、`error.rs`、`ports.rs`、`runtime.rs`、`settings.rs`、`state.rs`、`mod.rs`）。
- 工具：`crates/oc-core/src/harness/tools/team/{mod,format,spawn,send_message,check_inbox,list}.rs`；`HarnessSettings.team` 与 `default_code_rules` 策略规则接入；`SubagentManager` 子代理白名单排除团队工具。
- 持久化：baseline 新增 `teams`/`team_members`/`team_messages`（`migrations/baseline/team.rs`）；新增 SeaORM 实体、Mapper、`TeamRepository` 端口与 `SqliteTeamRepository`；`Repositories.team` 装配；配置种子 `seeds/team.rs` 4 条。
- 协议与配置：`oc-protocol` 新增 4 个工具名常量（无 schema 变更，`PROTOCOL_VERSION` 不变）；`config_system` 新增 4 个配置键；`RuntimeConfig` 解析并校验；配置总数 101。
- 交付文档：新增 `docs/adr/0007-agent-teams.md`；更新 `docs/adr/README.md`、`docs/design/harness/{05,10,12,14,README}.md`、`docs/standards/agent-verified-components.md` 与本文件。

### 11.2 测试与门禁

- 团队专项测试共 18 个全部通过：
  - 白盒 `src/testing/team.rs` 6 个（配置校验、消息帧/转义/截断、状态/消息类型/lead 寻址映射、白名单、预算收敛、默认值与边界）；
  - 集成 `tests/team_persistence.rs` 2 个（团队/成员身份与配额/名称唯一/隔离、邮箱原子领取与重开持久化）；
  - `tests/team_runtime.rs` 3 个（初始 turn 与 lead 唤醒、idle teammate 多轮、忙碌 lead 延迟投递）；
  - `tests/team_coordination.rs` 3 个（共享任务板、`check_inbox` 单次消费、点对点与广播）；
  - `tests/team_tools.rs` 3 个（Harness 注册与默认策略、禁用不注册、工具执行与参数校验）；
  - `tests/team_validation.rs` 1 个（保留名/非法名/空字段/重名/嵌套/成员上限/关闭后不可发消息）。
- 门禁结果：`cargo fmt --all` 通过；`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；`cargo test --workspace --offline` 全绿（`oc-core` 白盒单测 95 个，含团队 6 个；4 个真实厂商契约测试按设计 `#[ignore]`）；`cargo xtask schema --check` 通过；`cargo xtask check` 通过；`cargo doc --workspace --no-deps --offline` 通过。
- 规模约束：本轮新增/修改生产文件均 ≤400 行（`manager.rs` 354、`worker.rs` 292、`recipients.rs` 107、`delivery.rs` 139、`tools/team/spawn.rs` 125 等），测试文件均 ≤500 行，函数体均 ≤50 行；`git diff --check` 无空白错误。

### 11.3 验收状态与边界

- 本批不包含：s16 结构化团队协议（shutdown/plan approval/permission 冒泡/消息优先级）、s17 任务 owner/claim/revision/CAS 自动认领、s18 Git worktree 隔离、跨进程/多实例消息总线与租约、跨重启 worker 自动恢复、RPC/UI 管理端点、fork 上下文与续聊。
- 用户已验收通过，`docs/adr/0007-agent-teams.md` 状态更新为“已接受”，并随本轮 `feat(team)` 提交推送。
