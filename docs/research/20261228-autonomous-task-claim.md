# 调研与决策：Autonomous Agents（s17 任务自主认领与 CAS）

- 日期：2026-12-28
- 关联需求/设计：Harness 20 项清单 s17 Autonomous Agents（Check the Board, Claim the Task）；`docs/design/harness/10-多Agent编排与Team.md`（任务板/调度）；`docs/design/harness/05-工具与执行系统.md`（工具管线）；`docs/design/harness/14-配置中心与执行环境.md`（配置中心）
- 关联规则：`AGENTS.md` 第 9、10、11 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`
- 状态：**已按方案 A 实施完成，待用户验收（2026-12-28）**
- 调研结论（推荐方案 A）：
  1. 扩展既有 `tasks`（s12）为可认领任务板：新增 `owner_session_id`/`owner_name`/`revision`（每次变更 +1，初始 1）；`TaskItem` 增加 `owner: Option<TaskOwner>` 与 `revision`；`TaskOwner { session_id, name }`，显示名缺失时回退 `session_id`，lead 认领时规范化为 `lead`。
  2. `TaskRepository` 增加原子 `claim`（指定任务或 `claim_next` 扫描下一个可认领任务）与带 `expected_revision` 的 CAS `update_status`、`release_owned_by`；所有检查与更新在同一 SQLite 事务内完成（`WHERE id=? AND revision=?` 条件更新并检查 `rows_affected`），不引入新依赖、不新增表。
  3. 认领语义对齐 Claude Code/OpenClaude/DeepSeek：仅 `pending` 且未被他人拥有、且 `blocked_by` 全部完成的任务可认领；认领后 `status=in_progress`、写入 owner、`revision+1`；同一 owner 同时只能持有一个未完成任务（busy check 原子化）；完成/释放/重开需 owner 或 team lead；完成要求 `in_progress→completed`，释放为 `in_progress→pending` 并清空 owner。
  4. 接入 AgentLoop/运行时：新增 `task_claim` 工具（`id?` + `expected_revision?`；省略 id 自动取下一个可认领任务），`task_update` 携带必填 `expected_revision` 做 CAS，`task_list`/`task_get` 展示 owner 与 revision；teammate worker 的 IDLE 阶段按“inbox/协议消息优先 → 扫描任务板 `claim_next` → 有空转→按 `team.idle_poll_ms` 轮询”的顺序自组织认领，认领成功后以 harness 任务提示启动下一轮 ReAct Loop；worker 退出（失败/取消/优雅停止）时释放自己名下的 in_progress 任务。
  5. 新增 2 条 `team.*` 配置（配置总数 104 → 106）：`team.auto_claim_tasks`（boolean，默认 true）、`team.idle_poll_ms`（duration_ms，默认 5000，100..=60000）；内置工具 38 → 39（新增 `task_claim`，默认 Allow）；不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）。

## 1. 问题与约束

- 问题：s15/s16 已提供共享任务板与持久 teammate worker，但队友只能等待 lead 消息或显式任务分配；任务没有 owner/revision/CAS，lead 需要手动为每个任务分配负责人，无法扩展；并发更新可能静默覆盖； teammate 退出/失败可能遗留 in_progress 任务。
- 目标：完成 s17 的“队友自查任务板、自主认领、CAS 保护、完成后继续找活”的自治闭环，并真正接入 `StateMachineAgentLoop`/teammate worker 运行路径，而非只提供未被装配的库代码。
- 非目标：s18 Git worktree 隔离与写范围隔离；lead 按名称 reassign（需要名字解析）；任务删除/归档；任务生命周期 Hooks（`TeammateIdle`/`TaskCreated`/`TaskCompleted`）；任务租约心跳/过期抢占（方案 C）；跨进程 worker 恢复；Orchestrator/ReviewGate；不新增表、不改变对外协议。
- 不可违反的不变量：
  1. SQLite 是唯一真相源；`tasks` 变更只改单一 baseline，SeaORM + DDD 分层，SQL 只在仓储实现中。
  2. 工具必须经 `ToolRegistry`/`ToolExecutor`/`ReActAgent` 实际装配运行；认领必须在事务内原子判定，不得出现两个 owner 同时持有同一任务。
  3. 任务板操作遵循权限：teammate 只能更新自己拥有的任务（或 lead 操作任意任务）；未完成的依赖阻塞认领；`expected_revision` 不匹配必须显式失败而非覆盖。
  4. 空闲循环必须先处理 inbox/协议消息（shutdown/plan/lead 消息优先），再扫描任务板，不能因任务轮询饿死控制消息。
  5. 开发期不保留内部兼容别名/旧字段；破坏性内部变更直接更新 baseline、调用方与测试。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28；提交号为各 `references/<project>` 的 `git rev-parse --short=12 HEAD`。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 可借鉴与不适用项 |
|---|---|---|---|---|---|
| claude-code | `ff48a07d3757` | 直接相关（对外文档与提示词） | `references/system-prompts-leaks/Anthropic/claude-code/claude-code-sonnet-4.6.md`（TaskList/TaskUpdate 章节 `:3136-3340`） | 任务状态 `pending/in_progress/completed`；`owner` 为 agent 名称；`blockedBy` 未完成不可认领；提示明确“TaskList 查找 pending、无 owner、无未完成依赖；用 TaskUpdate 设置 owner 认领；完成后立即标记 completed”；官方文档描述 self-claim | **采用**：owner+状态+依赖的语义、self-claim 流程、claim 前读取最新 revision/状态；**不采用**：文件锁存储、`deleted` 状态、完整 activeForm/metadata 字段 |
| openclaude | `02223d95c6c8` | 直接相关（最完整实现） | `src/utils/tasks.ts:541-720`（`claimTask`/`claimTaskWithBusyCheck`）、`src/utils/swarm/inProcessRunner.ts:595-760`（`findAvailableTask`/`tryClaimNextTask`/`formatTaskAsPrompt`）、`src/tools/TaskUpdateTool/TaskUpdateTool.ts:155-300`、`src/tools/TaskListTool/prompt.ts` | 文件锁 + task-list 级锁保证“读-检查-写”原子；claim 校验 owner/已完成/未完成依赖；`checkAgentBusy` 原子保证 agent 只持有一个未完成任务；IDLE 轮询优先处理 shutdown/消息，再 `tryClaimNextTask` 并注入任务 prompt；teammate 标 in_progress 未给 owner 时自动补自己名字；owner 变更通知邮箱 | **采用**：`owner_busy`、`blockedBy` 语义、IDLE 先 inbox 后任务板、认领后注入任务 prompt、claim 失败不注入；**不采用**：文件锁/JSON 文件（本项目 SQLite 单写者事务）、mailbox 通知（本项目已有邮箱/唤醒）、500ms 轮询（可配置 `idle_poll_ms`） |
| deepseek-harness | `e018ed8b99ec` | 直接相关（CAS/状态机最完整） | `packages/team/agent-team/src/{task-board.ts,task-view.ts,types.ts}`、`packages/team/tool-agent-team/src/index.ts` | `TeamTaskSnapshot { id, revision, subject, description, status, ownerId?, ownerName?, blockedBy, writeScopes }`；所有变更 CAS `expectedRevision`；动作 `claim/release/edit/set_dependencies/complete/reopen/reassign/delete`；claim 要求 pending+ready+非他人所有；`taskReady` 派生 `ready`/`writeScopeWarnings`；`ownerId` 与不可变 `ownerName` 分离；**“Task readiness never starts an owner”**（任务变化不自动唤醒 owner，由 agent 自行认领） | **采用**：revision CAS、`TaskOwner`（id+name）、`claim/release/complete/reopen` 语义、ready 派生、待认领扫描顺序；**不采用**：Lead 日志+投影架构、writeScopes/警告、deleted、按 agent 名 reassign（本批不含）、按名称解析 assignee |
| cline | `9989d14323e8` | 相关（调度 CAS/租约） | `sdk/packages/shared/src/tasks.ts:60-100`、`sdk/packages/core/src/tasks/store/sqlite-task-store.ts:412-680`、`agenda-task-manager.ts` | `AgendaTaskRecord { revision, approvedRevision, automationEligible, assignee, priority, availableAt, expiresAt }`；`updateTask` 必须 `expectedRevision` 且 SQL `WHERE task_id=? AND revision=?`；`updateTaskState` 不增 revision 但校验；run 记录含 `claimToken/claimUntilAt/claimedAt` 作为自动化执行租约 | **采用**：SQL 条件更新做 CAS、revision 冲突显式错误、变更与审批版本绑定思想；**不采用**：审批流（approvedRevision）、自动化 run 租约/claimToken（本批方案 A 不引入租约，留作方案 C）、agenda 类型/优先级/过期窗口 |
| minimax-code | `83d6ef829e74` | 相关（团队计划/派发） | `packages/local-runtime/src/team/api.ts:15-110`、`packages/tui/src/tui/agent-team/{model,panel}.ts` | `LocalTeamPlanRecord { owner_session_id, owner_agent_name, cycle, results }`；`LocalTeamPlanTask { id, title, assignedTo?, dependsOn, prompt }`；`dispatchTeamTask/cancelTeamTask` 由 lead 显式派发；成员状态投影展示当前 task | **采用**：owner_session_id/owner_agent_name 双字段、任务 owner 与 UI 状态投影分离；**不采用**：plan 级 owner 替代任务级 owner、显式 dispatch 模型（本批目标是自组织认领）、文件持久化 plan |
| grok-build | `2bdd1d6a6369` | 低（后台任务/子代理） | `crates/common/xai-tool-types/src/task.rs`、`crates/codegen/xai-grok-tools/src/implementations/grok_build/scheduler/*` | `task`/`get_task_output`/`wait_tasks`/`kill_task` 是子代理与后台任务工具，含 `task_id`/`isolation`/`resume_from`；无共享任务板/claim/owner 语义 | **不采用**：后台任务工具模型；`resume_from`/`isolation: worktree` 留 s18 |
| codex | `c38deaad7415` | 低 | `references/codex/codex-rs` 中 `multi_agents` 相关规范与工具定义 | 多 Agent 为 spawn/send/list/close + 深度限制；无共享任务板、owner/revision/claim | **不采用**（仅确认消息/委派模型与任务板正交） |
| opencode | `b12e47f12dbd` | 低 | `specs/v2/tools.md`、`packages/core/src/session/*` | SQLite inbox + todo 工具；未检索到共享任务板 owner/claim/revision | **不采用**（消息队列语义已用于 s15 邮箱） |
| qwen-code | `b41dd7011df8` | 低 | `packages/core/src/config/sub-session-spawner.ts`、后台任务/通知代码 | 子会话与后台任务通知（`task-notification`）；无共享任务板 claim | **不采用** |
| gemini-cli | `65067659da4d` | 低 | `packages/core/src/tools/*` | 工具集含文件/shell/搜索；未检索到任务板 owner/claim | **不采用** |
| openhands | `d013c64a6b05` | 低 | `src/hooks/use-task-list.ts`、`src/routes/task-list-tab.tsx` | `TaskTrackerObservation` 的纯 UI 任务列表投影（todo/in_progress/done），无多 Agent 共享/认领 | **不采用** |
| crush | `815e0190c71d` | 低 | `internal/proto/session.go`、`internal/acp/tools_test.go` | 会话级 `Todos` 列表，无 owner/claim | **不采用** |
| goose | `bdaead165409` | 低 | `crates/goose/src/hooks/mod.rs`、文档 | 扩展/会话与 hooks；未检索到共享任务板 claim | **不采用** |
| pi | `a6f957f279b5` | 低 | `packages/tui/src/tui.ts`、`packages/chord/*` | TUI/工具编排；未检索到共享任务板 claim | **不采用** |
| aider | `5dc9490bb35f` | 低 | 仓库代码检索 | 单 Agent 编辑循环，无任务板/认领 | **不采用** |
| rig | `96958b725c2c` | 中（语义对照） | `plugins/rig-basics/src/subagents.rs` | 子代理 `task`/`message`/`wait` 与请求/报告消息；无共享任务板/CAS | **不采用**（消息模型已借鉴） |
| system-prompts-leaks | `b805324127e6` | 直接相关（提示词） | `Anthropic/claude-code/claude-code-sonnet-4.6.md`（TaskList/TaskUpdate） | 规定 TaskList pending/no owner/unblocked、TaskUpdate owner 认领与完成后立即完成标记 | **采用**：工具提示词语义与“完成后立即标记”约束写入本项目工具描述与 teammate 提示词 |

## 3. 网络检索记录

检索日期：2026-12-28。内置 `web_search` 后端本次返回 "search failed: gemini/gemini-2.5-flash All connection attempts failed"；按规范改用本机网络直连（`curl`/`Invoke-WebRequest`）实际抓取官方文档、Bing RSS、GitHub API、raw.githubusercontent、arXiv 与 Crossref，并记录 URL 与结果。

| 检索词/目标 | 方式与 URL | 版本/日期/证据 | 结论 |
|---|---|---|---|
| Harness 20 项清单 s17 描述 | `https://learn.shareai.run/zh/layers/`、`https://learn.shareai.run/zh/s17/`（HTTP 200） | 页面标题 “s17 Autonomous Agents — Check the Board, Claim the Task”；idle_poll（5s）、scan_unclaimed_tasks（pending+无 owner+依赖完成）、claim 设置 owner+in_progress、WORK/IDLE/SHUTDOWN 三阶段；引用 CC `tryClaimNextTask`/`claimTask`/`claimTaskWithBusyCheck` | 确认 s17 核心验收语义；轮询间隔/空闲超时作为可配置项而非照抄教学常量 |
| Claude Code Agent Teams 官方文档 | `curl https://code.claude.com/docs/en/agent-teams`（HTTP 200，528KB） | 章节 “Assign and claim tasks”：lead 创建、teammates 自行认领；三状态 + blocked；self-claim 明确“完成一个任务后自行领取下一个 unassigned/unblocked 任务”；Hooks 含 TeammateIdle/TaskCreated/TaskCompleted | 采用 self-claim 与 blocked 语义；任务生命周期 hooks 列为后续项 |
| AgentScope 最新源码 | `git clone --depth 1 --filter=blob:none --sparse https://github.com/agentscope-ai/agentscope` → `src/`；HEAD `a6a0774a7721`（2026-12-28） | `src/agentscope/state/_task.py`（`Task { id, subject, description, state, owner, blocks, blocked_by }`）、`tool/_task/{_create_task,_update_task,_get_task,_list_task}.py`、`pipeline/_team_pipeline.py`（TeamAssign 由 leader 指派） | 有任务模型与 owner 字段但无 revision/CAS/共享 claim 板；TeamPipeline 为 leader 指派模型。**例外于“至少 3 个外部框架”**，已纳入对比 |
| Microsoft Agent Framework 最新源码 | GitHub API `microsoft/agent-framework` HEAD `e643cf85e1fe`（2026-12-26）；raw `MagenticProgressLedger.cs` | Magentic 编排维护 Task/Progress Ledger（is_request_satisfied/is_in_loop/is_progress_being_made/next_speaker/instruction），无逐任务 owner/claim/revision | 采用“可审计任务板+进展状态”思想；不采用 LLM 选择下一位发言人的集中调度（本批保持 Pull 自认领） |
| CrewAI 最新源码 | `https://raw.githubusercontent.com/crewAIInc/crewAI/7122963e4f05/lib/crewai/src/crewai/task.py`（HTTP 200，69KB） | `Task { agent, context: list[Task], async_execution, guardrail... }`，按 Crew 顺序/显式分工执行，无共享任务板/owner claim/CAS | 不采用（静态分工模型不适合动态自组织） |
| LangGraph 最新仓库 | GitHub API `langchain-ai/langgraph` HEAD `b792412387b6`（2026-12-26）；docs 路径 `docs/docs/concepts/multi_agent.md` 返回 404 | 多 Agent 以图状态/handoff/supervisor 协调；未发现内置共享任务板 claim/revision | 不采用（协调在编排层而非任务板） |
| OpenAI Agents SDK | GitHub API `openai/openai-agents-python` HEAD `d5880694c1e9`（2026-12-28）；`docs/handoffs.md` 存在 | 以 handoff/guardrail/session 为中心，无共享任务板 | 不采用 |
| PydanticAI | GitHub API `pydantic/pydantic-ai` HEAD `acfda1caa3ef`（2026-12-28）；`docs/agent-delegation.md` 路径 404 | 委派/子代理模式，未发现共享任务板 claim/CAS | 不采用 |
| Mastra | GitHub API `mastra-ai/mastra` HEAD `cba5d5ad4ab5`（2026-12-28） | 工作流/Agent 编排框架，未发现任务板 claim；与本地 Rust Harness 主题不直接相关 | 不采用 |
| rig 最新仓库 | GitHub API `0xPlaygrounds/rig` HEAD `9c6b251045f5`（2026-12-28）；本地 `references/rig` `96958b725c2c` | 子代理 `task`/`message`/`wait`/报告消息，无共享任务板 | 不采用（消息语义已在 s15/s16 借鉴） |
| SeaORM 2.0.4 | `https://docs.rs/sea-orm/2.0.4/sea_orm/`（HTTP 200）；workspace 固定 `=2.0.4` | 首页无 optimistic 术语；本项目已有 SeaORM 条件更新 CAS 先例（cron `claim_due`） | 复用 SeaORM 事务 + `update_many().filter(Column::Revision.eq(...))` 条件更新，不引入新 crate |

## 4. 外部 Agent 框架对比

| 框架 | 任务模型 | 认领/所有权 | 并发控制 | 对本项目结论 |
|---|---|---|---|---|
| AgentScope `a6a0774a7721` | `AgentState.tasks_context.tasks`：`Task { id, subject, description, state, owner, blocks, blocked_by }`；`TaskCreate/TaskUpdate/TaskGet/TaskList` 工具 | owner 可写，无 owner 锁/claim 专用方法；`TeamPipeline` 由 leader `TeamAssign` 显式指派 | 单 Agent state 内存模型，无 revision/CAS | 借鉴 Task 字段与依赖语义；不采用 leader 显式指派作为唯一分配方式 |
| Microsoft Agent Framework `e643cf85e1fe` | Magentic Task Ledger + Progress Ledger | 无 owner 字段；由 orchestrator 选择 next_speaker | 编排状态由 orchestrator 串行推进 | 借鉴可审计任务/进度状态；不采用集中 next-speaker 调度 |
| CrewAI `7122963e4f05` | `Task.agent` + `context` 依赖 | 创建时/执行前静态绑定 agent | Crew 顺序/异步执行，无 claim CAS | 不采用 |
| LangGraph `b792412387b6` | 图状态/handoff/supervisor | 无共享任务板 | 图执行状态 | 不采用 |
| OpenAI Agents SDK `d5880694c1e9` | Handoff | 无共享任务板 | Run 内串行 | 不采用 |
| PydanticAI `acfda1caa3ef` | Agent delegation | 无共享任务板 | 委派调用 | 不采用 |
| rig `9c6b251045f5` | 子代理 task/message/wait | 请求/应答消息 | 消息队列 | 不采用（已有 s15 邮箱/worker） |

## 5. 理论基础与论文映射

| 理论/论文 | 来源与核验 | 对本项目设计的映射 | 适用边界/不适用原因 |
|---|---|---|---|
| Contract Net Protocol（任务公告-投标-授标） | Reid G. Smith, IEEE Transactions on Computers, 1980；Crossref DOI `10.1109/TC.1980.1675516`（2026-12-28 核验） | 任务板即“公告板”：任务公告（pending/unowned/ready）→ 成员认领（claim）→ 授标（owner+in_progress）；单 owner 避免重复执行 | 本项目为单机同构 LLM 队友，不实现竞价/投标评分；用“先到先得 + 原子 CAS”替代招投标协议 |
| Blackboard Architecture | Barbara Hayes-Roth, Artificial Intelligence 26(3), 1985；Crossref DOI `10.1016/0004-3702(85)90063-3`（2026-12-28 核验） | 共享任务板是持久 blackboard：所有队友读写同一状态，owner/revision 是黑板的一致性元数据；调度与知识源解耦 | 不引入复杂黑板控制调度器；调度仍由 teammate 空闲轮询 + lead 显式操作组成 |
| Optimistic Concurrency Control（OCC） | H. T. Kung & John T. Robinson, ACM TODS 6(2), 1981；Crossref DOI `10.1145/319566.319567`（2026-12-28 核验） | 任务 `revision` 作为版本号：`task_update`/指定认领必须携带 `expected_revision`，`UPDATE ... WHERE revision=?`，冲突显式返回并提示重新读取；`claim_next` 在事务内完成读-判-条件写 | 单写者 SQLite 下冲突少；仍需 CAS 防止模型基于陈旧读取覆盖状态 |
| Why Do Multi-Agent LLM Systems Fail? | Cemri et al., arXiv:2503.13657（`https://arxiv.org/abs/2503.13657` 标题核验，2026-12-28） | 多 Agent 失败常源于任务规范/职责/验证不清；用显式任务板（subject/description/owner/status/revision）与完成约束减少协调漂移，并保留可审计状态 | 论文是失败模式分类，不提供具体实现；本批不引入 verifier/ReviewGate |

## 6. 开源组件成熟度矩阵

| 候选 | 版本/许可证 | 维护与采用 | 覆盖能力 | 契合度 | 结论 |
|---|---|---|---|---|---|
| SeaORM + SQLite（现有） | `=2.0.4`，MIT/Apache-2.0 | 活跃；本项目唯一持久化栈 | 事务、条件更新（CAS）、查询构建器 | 完全契合（已有 baseline/实体/Mapper/仓储） | **复用**（无新依赖） |
| 现有 `TaskRepository`/`task_*` 工具/`BoardScopedTaskRepository` | s12/s15 本项目 | 已验收并测试 | 任务 CRUD、依赖、共享 lead 板 | 直接扩展 | **复用并扩展** |
| Tokio `time`/`select!`（现有） | `tokio 1.55.1`，MIT | 标准生态 | IDLE 轮询、取消、唤醒 | 高 | **复用** |
| 外部任务队列（`apalis`/`sqlx` job queue 等） | — | 通用任务队列与后台作业 | 作业重试/worker 池 | 低：本项目任务板是领域状态机（owner/依赖/revision/工具语义），不是作业队列 | **不采用**（记录排除） |
| 文件锁（`proper-lockfile`/`fs2`） | — | 参考 Agent（CC/OpenClaude）采用 | 文件级读改写锁 | 低：SQLite 单写者事务天然串行且唯一真相源 | **不采用** |
| 分布式租约/心跳（Cline claimToken 模式） | — | Cline 仅用于自动化 run | claim 过期回收 | 中：可解决进程崩溃后 in_progress 孤儿；但本批 worker 退出已同步释放，跨进程恢复未纳入 | **不采用（留方案 C/后续）** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：SQLite 事务 CAS + owner/revision + IDLE 自动认领**
   - `tasks` 增 `owner_session_id`/`owner_name`/`revision`；`claim`/`claim_next`/`update_status(expected_revision)`/`release_owned_by`。
   - 单 owner 同时仅一个未完成任务（`OwnerBusy`）；依赖未完成 `Blocked`；`task_update` 必填 `expected_revision`；owner 或 lead 才能更新。
   - teammate worker IDLE：inbox/协议消息优先 → `claim_next` → 有任务则以任务提示进入下一轮 AgentLoop；无任务按 `team.idle_poll_ms` 轮询；worker 退出释放名下 in_progress。
   - 新增 `task_claim` 工具（省略 id 自动领取下一个可认领任务）；`team.auto_claim_tasks`（true）/`team.idle_poll_ms`（5000）；配置 104→106，工具 38→39。
   - 代价：空闲轮询有最多 `idle_poll_ms` 发现延迟；同一 owner 若未完成已认领任务则需人工/lead 释放后才会继续认领。
2. **方案 B：仅工具驱动认领，不改 worker 空闲循环**
   - 只加 owner/revision/CAS 与 `task_claim` 工具，由 lead 消息或模型显式调用认领；无空闲轮询。
   - 优势：实现更小、无轮询；代价：不满足 s17 “自查任务板、自主认领”的验收核心（队友空闲不会主动找活）。
3. **方案 C：方案 A + 任务租约/心跳过期回收**
   - 在 A 基础上增加 `claim_expires_at_ms`/心跳续约/过期抢占（参考 Cline claimToken 与设计文档 TaskBoard 的 lease/epoch）。
   - 优势：进程崩溃后 in_progress 可自动回收；代价：需额外租约配置、续约语义、时钟测试与迟到任务副作用风险，超出 s17 最小闭环。

### 7.2 推荐方案

- 推荐 **方案 A**：与 Claude Code/OpenClaude/DeepSeek 已验证语义一致，直接落入现有 SQLite/SeaORM 与 `ReActAgent`/teammate worker，不新增依赖，且能完整接入 AgentLoop 实际运行；租约回收留待后续（若需要可独立 ADR）。
- 默认配置：`team.auto_claim_tasks=true`、`team.idle_poll_ms=5000`（100..=60000）。
- 放弃 B 的原因：无法满足 s17 自主认领；放弃 C 的原因：范围/风险大且与本地单进程 worker 模型不匹配（worker 退出同步释放已覆盖常规场景）。
- 自研边界：任务认领状态机、CAS 结果类型、IDLE 认领接入与提示词；不重复实现数据库事务、锁、Agent 循环、消息邮箱。

## 8. 用户确认

- 确认方式：已调用选项式 `message_user__request_user_input` 提交 3 组选项（方案 A/B/C、owner 身份、`task_update` CAS 策略），工具返回 `request_user_input is unavailable in Default mode`；按 `AGENTS.md` 第 9 节记录原因并采用推荐方案。
- 确认结果：采用**方案 A**（SQLite 事务 CAS + owner/revision + IDLE 自动认领 + `task_claim` + 2 条配置）；owner 使用 `session_id + 显示名称`；`task_update` 强制 `expected_revision`；不采用方案 B/C。
- 关联 ADR：`docs/adr/0009-autonomous-task-claim.md`。

## 9. 实现边界、风险与不采纳项

- 目标：`tasks` 扩列与实体/Mapper/baseline；`TaskRepository` 新增 claim/claim_next/update_status(CAS)/release_owned_by；`BoardScopedTaskRepository` actor 注入；`task_claim` 工具、`task_update` CAS、`task_list/get` 展示；teammate worker IDLE 自动认领与退出释放；2 条配置；测试与文档/ADR。
- 非目标：s18 worktree；lead 按名字 reassign；删除/归档；任务 hooks；租约过期/心跳；Orchestrator/ReviewGate；协议 DTO/schema 变更；跨进程恢复。
- 失败/并发/恢复语义：
  1. 并发认领：SQLite 单连接 + 事务；`claim_next` 在事务内扫描并按 `revision` 条件更新，`rows_affected=1` 才算成功；否则重试候选或返回无任务；两个队友不会同时获得同一任务。
  2. 陈旧更新：`task_update`/指定 `task_claim` 校验 `expected_revision`，不匹配返回冲突并附当前 revision，由模型重新读取；不静默覆盖。
  3. 依赖未完成：认领与 pending→in_progress 都检查 `blocked_by` 全部 completed，否则返回 `Blocked` 及缺失 id。
  4. 单 owner 单活跃任务：owner 已持有其他未完成任务时返回 `OwnerBusy`，避免队友并发堆积任务；完成/释放后可继续认领。
  5. worker 退出：失败/取消/优雅停止时 `release_owned_by` 将其 in_progress 任务释放回 pending（清 owner、revision+1）；DB 失败仅记录告警不阻塞退出。
  6. 空闲轮询与协议优先级：每轮先 claim 邮箱/控制消息，再扫描任务；等待时 `wake`/`shutdown_rx`/poll 三路 select，shutdown 与消息可立即唤醒，不被轮询延迟。
  7. 进程崩溃：进程内 worker 消失后任务可能保留 in_progress（本批不做租约回收，lead 可在 UI/`task_update` 释放）；明确记录为后续能力。
- 不采纳项：文件锁存储、后台作业队列替代任务板、lead 显式派发作为唯一方式、leader 模型代批、租约心跳（方案 C）。

## 10. 验收与回归计划

- 验收标准：
  1. 模型/仓储：`TaskItem` 含 `owner`/`revision`；创建 revision=1；claim 设置 owner+in_progress 且 revision+1；claim_next 只选 pending+无 owner+依赖全部完成的任务并按创建顺序；busy/blocked/already owned/not pending/revision conflict 均返回显式结果。
  2. CAS：`task_update` 必填 `expected_revision`，冲突返回当前 revision 不覆盖；owner 或 lead 才能完成/释放/重开；完成后 revision 递增且 owner 保留；释放/重开清空 owner 并回 pending。
  3. 工具：`task_claim` 已注册并默认 Allow；指定 id 认领/省略 id 自动认领/无可用任务返回说明；`task_list`/`task_get` 显示 owner 与 revision；teammate 白名单包含 `task_claim` 且走 `BoardScopedTaskRepository` 注入 actor 名称。
  4. 运行时/AgentLoop：teammate worker 空闲时自动认领可执行任务并以其提示运行下一轮 `StateMachineAgentLoop`；完成任务后循环认领下一个；依赖完成后任务可被认领；`team.auto_claim_tasks=false` 不自动认领；worker 被关闭时释放其 in_progress 任务；inbox/控制消息优先于任务扫描。
  5. 配置：`team.auto_claim_tasks`/`team.idle_poll_ms` 进入 baseline 种子与 RuntimeConfig（配置总数 106）；范围校验生效；工具总数 39。
  6. 文档：新增 ADR-0009；更新 05/10/12/14/README/组件实证清单；`cargo xtask schema --check` 通过（无协议变更）。
- 测试层级：
  - 仓储契约 `tests/task_claim_repository.rs`：claim/claim_next/CAS/busy/blocked/release/持久化与并发唯一认领。
  - 工具 `tests/tasks.rs`（扩展）或 `tests/task_claim_tools.rs`：工具注册/策略/参数校验/错误语义/teammate 共享板 actor。
  - 运行时 `tests/team_autonomous.rs`：真实 Harness + 路由 Provider +  teammate worker 自动认领/完成下一个/依赖解锁/关闭释放/禁用开关。
  - 白盒 `src/testing/team.rs`、配置 `tests/runtime_config.rs` 同步。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`git diff --check`；生产文件 ≤400 行、测试 ≤500 行。提交/推送在用户验收后执行。

## 11. 实施结果（2026-12-28，待用户验收）

- 实现清单：
  - 领域与规则：`harness/tasks/{types,error,rules,mod}.rs`（`TaskOwner`、owner/revision、`TaskClaimRequest`/`TaskClaimOutcome`、`TaskUpdateRequest`/`TaskStatusOutcome`、纯规则 `check_claim`/`plan_transition`/`busy_task`/`is_claimable`）。
  - 持久化：baseline `tasks` 增加 `owner_session_id`/`owner_name`/`revision` 与 `idx_tasks_session_status_created`，实体与 Mapper 同步；`SqliteTaskRepository` 拆为 `repositories/task/{mod,claim,update}.rs`，事务内实现 CAS 认领、`claim_next` 扫描、`update_status` 与 `release_owned_by`；`BoardScopedTaskRepository` 注入 lead 任务板与 teammate actor。
  - 工具与策略：新增 `tools/tasks/claim.rs`（`task_claim`）、`task_update` 必填 `expected_revision`、`task_list`/`task_get` 展示 owner 与 revision；`TASK_CLAIM` 加入默认 Allow 列表并注册进 `InMemoryToolRegistry` 与 `TeamToolRegistry`（内置工具 39）。
  - AgentLoop 装配：`team/worker.rs` 的 `next_turn_input` 固定顺序为 inbox/协议消息 → `claim_next_task_prompt` → 空闲等待；`wait_for_work` 三路 `select` 支持 `team.idle_poll_ms`；认领成功用 `message::claimed_task_prompt` 启动下一轮 ReAct/AgentLoop；`finish_worker` 在失败/取消/优雅停止时释放名下 in_progress 任务；`team/prompt.rs` 更新 teammate 提示词。
  - 配置：`team.auto_claim_tasks`、`team.idle_poll_ms` 进入 `config_system`、`RuntimeConfig`、`TeamSettings::validate` 与 `seeds/team.rs`（配置总数 106）。
  - 文档：新增 `docs/adr/0009-autonomous-task-claim.md`；同步 ADR README、设计文档 05/10/12/14/README 与 `docs/standards/agent-verified-components.md`。
- 测试结果：
  - 新增 `tests/task_claim_repository.rs`（5）、`tests/team_autonomous.rs`（5）；更新 `tests/tasks.rs`、`tests/runtime_config.rs`、`src/testing/tasks.rs` 与共享夹具。
  - `cargo test --workspace --offline`：97 个测试套件全部通过（0 失败）。
- 门禁结果（2026-12-28）：
  - `cargo fmt --all` 通过；`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；`cargo xtask schema --check` 与 `cargo xtask check`（含 `cargo doc --workspace --no-deps`）通过；`git diff --check` 通过。
  - 规模检查通过：生产文件 ≤400 行（`repositories/task/` 拆分后最大 `update.rs` 186 行）、测试 ≤500 行（`task_claim_repository.rs` 427 行、`team_autonomous.rs` 329 行）、生产函数 ≤50 行。
- 未纳入本批（保持非目标）：s18 Git worktree 隔离、lead 按名 reassign、任务删除/归档、任务生命周期 hooks、租约/心跳过期回收、跨进程 worker 恢复、对外协议 DTO/schema 变更。
