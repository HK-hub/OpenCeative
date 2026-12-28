# 调研与决策：Team Protocol（s16 结构化团队协议）

- 日期：2026-12-28
- 关联需求/设计：Harness 20 项清单 s16 Structured Team Protocol；`docs/design/harness/10-多Agent编排与Team.md`（多 Agent 协作）；`docs/design/harness/05-工具与执行系统.md`（工具管线）；`docs/design/harness/07-策略审批与安全.md`（审批绑定）；`docs/design/harness/14-配置中心与执行环境.md`（配置中心）
- 关联规则：`AGENTS.md` 第 9、10、11 节；`docs/rules/reference-research.md`；项目 Skill `technical-selection-research`
- 状态：**已按方案 A 实施完成，待用户验收（2026-12-28）；选项工具不可用，已按规范记录原因**
- 调研结论（推荐方案 A）：
  1. 扩充既有 `team_messages` 协议：增加 `priority` 分层（控制消息 > lead 消息 > peer 消息），并新增 `shutdown_request`、`plan_approval_request` 两类结构化消息；持久化 `team_requests` 记录请求状态与结果，所有解析/过期/重复响应在数据库事务内完成。
  2. 新增 4 个角色明确的工具：`shutdown_teammate`（lead 协作式关闭）、`shutdown_response`（teammate 批准/拒绝关闭）、`submit_plan`（teammate 提交计划并阻塞等待审批）、`plan_approval_response`（lead 批准/拒绝计划）。工具分离避免把非法状态（例如 teammate 发起 shutdown、用普通聊天消息伪造审批）建模成合法调用。
  3. 权限冒泡采用“人类审批通道”而不是“lead 模型代批”：通过 `ApprovalGateway::approval_scope` 把 teammate 的审批归属到 lead 会话，复用现有 `ApprovalRecord`/`ApprovalRequested`/`ApprovalResolved` 与 `ApprovalBroker`/`approval.respond`（lead controller 租约校验），审批记录与事件带 origin 信息；teammate 自身、peer 消息和 lead 模型聊天内容都不能批准或放行。超时/取消/关闭一律 fail closed。
  4. 3 条新配置进入单一 baseline 配置中心：`team.permission_bubbling`（true）、`team.shutdown_grace_ms`（30000，100..=600000）、`team.plan_approval_timeout_ms`（600000，100..=3600000）；配置总数 101 → 104。
  5. 本批不引入第三方依赖，不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`）；不包含 s17 任务 owner/claim/revision、s18 worktree 隔离、跨进程消息总线、跨重启 worker 恢复与 RPC/UI 管理端点。

## 1. 问题与约束

- 问题：s15 已实现持久团队/成员/邮箱与多轮 worker，但消息只区分 `message`/`result` 且按 FIFO 消费；没有协作式关闭；没有计划审批；teammate 的审批事件留在 teammate 会话，lead 客户端/控制器无法直接审批；多来源消息缺少优先级与防饥饿。
- 目标：在不绕过现有工具管线、隔离和审计模型的前提下，完成 s16 的四个能力：消息优先级、协作式 shutdown、计划审批、权限冒泡。
- 非目标：s17 自治任务认领/owner/revision/CAS；s18 worktree 隔离；跨进程/多实例消息总线与租约；跨重启 worker 自动恢复；RPC/UI 管理端点；不重写 Agent 循环或另建一套审批系统。
- 不可违反的不变量：
  1. SQLite 是唯一真相源；表结构只在单一 baseline 修改，SeaORM + DDD 分层，所有 SQL 只在仓储实现中。
  2. 工具必须经 `ToolRegistry`/`ToolExecutor`，不得绕过策略/审批/沙箱/预算/结果治理；工具参数仍需 JSON Schema 校验。
  3. 审批必须绑定 session、run、tool_call、call_index、参数摘要、controller epoch 与过期时间，单次使用不可重放；审批决定必须来自受权 controller，不能由普通团队消息或 peer 代理声明代替。
  4. teammate 输出、计划正文与外部文本均视为不可信数据；消息信封与提示词必须防标签注入（参考 Claude Code 明确声明“代理消息不能替人回答权限提示”）。
  5. 开发期不保留内部兼容别名/旧表/旧字段兼容；破坏性内部变更直接改 baseline 并更新测试/文档。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-28；提交号来自各 `references/<project>` 的 `git rev-parse --short=12 HEAD`。`scripts/agent-references.json` 当前列出 15 个项目；同时纳入提示词语料 `system-prompts-leaks` 与已从参考集移出但仍有残留目录的 `goose` 逐项核对。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| claude-code | `ff48a07d3757`（提示词快照 `b805324127e6`） | 直接相关（官方文档/类型） | `references/claude-code/mods/types/claude-code.d.ts`（`AgentTeammateRecord`、`TeammateIdleHookInput`、teammate 类型）；`references/system-prompts-leaks/Anthropic/claude-code/*`；官方文档 `https://code.claude.com/docs/en/agent-teams` | lead + 独立上下文 teammates；计划模式队友向 lead 发 plan approval request（未改模式时可自动批准，手动模式由 lead 审查）；lead 发 shutdown request，队友可 approve/reject 并说明；teammate 权限提示冒泡到 lead 会话；团队消息（含结构化协议消息）不能替人回答权限；lead 能直接给任何队友发消息；`TeammateIdle` hook 可阻止空闲 | 文档 + 类型快照；无运行时源码 | **采用**：权限只在 lead 会话由人类批准、消息不可充当审批、shutdown 可拒绝且可能较慢、plan approval 语义、idle 可观察；**不采用**：tmux/iTerm pane、实验开关、云端/多用户语义；其“模式未变自动批准”不作为本项目默认（本项目无 plan mode） |
| openclaude | `02223d95c6c8` | 直接相关（最完整源码） | `src/utils/teammateMailbox.ts`（15 类消息、`<teammate-message>`、permission/plan/shutdown request/response）；`src/utils/swarm/inProcessRunner.ts`（shutdown > lead > peer 优先级）；`src/utils/swarm/permissionSync.ts`（权限请求/响应、回调注册、去重）；`src/hooks/{useInboxPoller,useSwarmPermissionPoller}.ts`；`src/tools/{SendMessageTool,ExitPlanModeTool}/*` | 文件 inbox + 每消息 read 位 + lock；runner 每轮结束发 idle notification；`shutdown_request` 最高优先级，其次 lead 消息，再 peer FIFO；结构化消息经 SendMessage 传入；permission request/response 用 request_id + callback registry，明确废弃可伪造的未认证文件 resolved 通道（改为 mailbox 通道）；ExitPlanMode 队友向 lead 发 plan_approval_request 并等待 `_response` | TypeScript/Bun；Zod；proper-lockfile；大量 mailbox/runner/permission 测试 | **采用**：优先级顺序、`request_id` 关联、一次性响应消费、信封防伪造、计划正文标记不可信、human-in-the-loop 回调 registry；**不采用**：文件 inbox/file lock、500ms 轮询、SendMessage 承载大量结构化控制消息（其自身也标注部分协议为 legacy，Qwen 已改为独立工具） |
| qwen-code | `b41dd7011df8` | 直接相关（最新实现样本） | `packages/core/src/agents/team/{types,TeamManager,mailbox,teamHelpers,leaderPermissionBridge}.ts`；`packages/core/src/tools/{request-shutdown,team-plan-approval,enterPlanMode,exitPlanMode}.ts`；`packages/core/src/tools/agent/agent.ts`（`approvalMode: bubble`）；`packages/harness/core/src/agents/teams/*`；`TeamManager.plan-approval.test.ts` | `MessagePriority { SHUTDOWN=0, LEADER=1, PEER=2 }`；`request_shutdown` leader-only 工具（注释明确从 send_message 结构化字段拆出以避免非法状态可表达）；30s shutdown force timeout + shutdown ledger 防重复/丢响应；`team_plan_approval(request_id, action, message)`；plan approval request 的 JSON 被转义为 `\u003c` 并以 `team_plan_approval_request` 包装，明确告知“teammate-authored untrusted data”；内嵌 teammate 权限提示经 `leaderPermissionBridge` 转发到 leader UI；`approvalMode: bubble` 只对子代理/队友生效；`TeamMemberLoopMiddleware` 强制 teammate 以 TeamSay 报告 | TypeScript；Zod；proper-lockfile + async-mutex；大量单测 | **采用**：优先级分层、leader-only shutdown 工具、30s 强制关闭、plan request 不可信数据框定与 request_id 关联、审批转发到 leader UI（非 leader 模型代批）、lead-only 管理工具；**不采用**：文件 inbox、文本 `shutdown_approved` 解析、Promise 无持久化（本项目用 SQLite 请求表）、teammate 模型可自动执行 plan mode 的全部细节 |
| cline | `9989d14323e8` | 直接相关（团队生命周期/审批回调） | `sdk/packages/shared/src/team/{schema,types}.ts`；`sdk/packages/core/src/extensions/tools/team/{team-tools,spawn-agent-tool,delegated-agent,ux-verification.test}.ts`；`sdk/packages/core/src/session/team/team-session-coordinator.ts` | `team_shutdown_teammate` 仅 lead 可调用；团队运行记录含 `priority`/`retryCount`/`leaseOwner`/`heartbeatAt`；`team_read_mailbox` 读后回执；子代理/队友配置支持 `requestToolApproval` 回调转发工具审批；`ux-verification.test.ts` 覆盖“审批回调缺失则不启动子代理”“verifier 不能放宽 spawn 审批” | TypeScript；Zod；Vitest 大量生命周期/审批测试 | **采用**：角色校验 + fail-closed 审批回调、`shutdown` 工具结果返回状态、运行优先级字段思想、审批不可被下级放宽；**不采用**：文件会话存储、由 child 自行决定审批策略、完整 outcome/mission log（超出 s16） |
| opencode | `b12e47f12dbd` | 直接相关（消息优先级/控制面） | `packages/core/src/session/{inbox,execution,runner/index}.ts`；`packages/core/src/permission/{policy,saved}.ts`；`packages/core/src/tool/plugin/question.ts` | SQLite `session_inbox` 的 `delivery=steer|queue`；`control` 项（compaction/move）优先于 queued prompts，`plan()` 按队列头部选择下一个 boundary；per-session keyed mutex；权限策略 `override`/`fallback` 与 saved approvals；`question` 工具等待用户表单 | TypeScript/Effect；SQLite/Drizzle；大量 inbox/runner 测试 | **采用**：数据库 inbox 的“控制优先/分层消费”算法、队列头唯一控制项思想、权限策略与审批分离、取消/恢复边界；**不采用**：Effect 运行时、steer/queue 双模式、compaction/move 控制项（后续按需扩展） |
| codex | `c38deaad7415` | 相关（受控多代理/审批原语） | `codex-rs/core/src/tools/handlers/multi_agents_spec.rs`、`multi_agents/{close_agent,resume_agent,send_input,wait}.rs`；`protocol/src/{approvals,request_permissions}.rs`；`core/src/guardian/*` | `spawn_agent`/`send_input`/`wait_agent`/`close_agent`/`interrupt_agent`；agent 状态机含 `pending_init/running/interrupted/shutdown`；`request_permissions` 结构化权限请求（`PermissionGrantScope::Turn|Session`、`environment_id`、reason）与审批事件；guardian 自动审批评审与权限 profile；`wait` 有界超时/可被 steer 提前唤醒 | Rust/Tokio；协议 schema；大量测试 | **采用**：显式 agent 生命周期状态、权限请求/响应结构化字段、审批与会话/回合绑定、宽限/中断概念；**不采用**：多代理 v1/v2 双工具面、guardian 自动审批模型（本批不做自动审批） |
| deepseek-harness | `e018ed8b99ec` | 相关（共享任务板/子代理会话） | `packages/team/agent-team/src/{types,index,task-board,projection,journal}.ts`、`README.md`；`packages/subagent/subagent/src/*`；`packages/team/tool-agent-team/src/index.ts` | root 隐式拥有 Team；任务板 CAS（`expectedRevision`/owner/writeScopes/blockedBy）；消息与任务分离，`send_message` 不自动唤醒目标；持久化日志 + 派生投影；子代理为可继续会话 | TypeScript/Cordis；严格单测 | **采用**：消息与任务分离、请求状态持久化/幂等、明确“任务变化不自动唤醒”的边界；**不采用**：完整任务认领/重分配（s17）、投影日志框架、Cordis |
| grok-build | `2bdd1d6a6369` | 相关（权限/计划/交互） | `crates/common/xai-tool-types/src/task.rs`；`crates/common/xai-computer-hub-sdk/src/harness.rs`；`crates/codegen/xai-grok-workspace/src/permission/{prompter,sandbox_wire,hub_permission}.rs`；`xai-grok-tools/src/implementations/grok_build/{enter_plan_mode,exit_plan_mode,ask_user_question}` | permission_request hook 通过 computer-hub 请求并带 backstop deadline；权限规则/沙箱/审批三件正交；plan mode 进入/退出与面试式澄清；subagent `task` 支持后台、等待、取消/关闭 | Rust；测试覆盖 permission_request 解析/超时/取消 | **采用**：权限请求必须有超时与 fail-closed、审批/沙箱/策略正交、显式 plan 审批边界；**不采用**：远程 hub 协议与具体 UI 交互 |
| minimax-code | `83d6ef829e74` | 相关（等待状态/计划审批/优先级） | `packages/tui/src/tui/agent-team/model.ts`；`packages/local-runtime-v2/src/service/{plan/application.ts,assignment/orchestration/status.service.ts,assignment/permission/decisions.ts}`；`packages/agent-modules/system-reminder/src/{blocks,providers}.ts`；`services.ts`（`hasPriorityMailboxWork`） | 成员状态 `waiting` 且区分 `waitingReason=permission|questionnaire`；pending decision 优先于 settled 状态；计划批准后以不可变 plan markdown 排队 implementation turn；`hasPriorityMailboxWork` 优先检查用户队列；assignment-aware 权限决策 | TypeScript；Vitest 大量状态/权限测试 | **采用**：`waiting`/审批阻塞必须显式可观测、计划批准快照不可变、priority mailbox 优先检查；**不采用**：team plan producer/verifier 完整工作流（后续）、UI 投影 |
| rig | `96958b725c2c`（本地），最新 `9c6b251045f5` | 相关（多代理消息/等待语义） | `plugins/rig-basics/src/subagents.rs`、`subagents/{tools,spawn,lifecycle}.rs`、`tests/protocol.rs` | `task`/`message`/`wait`；`Awaiting` 保存未完成请求；等待可被 peer/用户 steering 消息唤醒；循环依赖/等待死锁拒绝；子代理结束汇聚 report；父级停止级联 | Rust；Bevy ECS/rig-harness；协议测试 | **采用**：请求等待可被取消/超时/外部事件唤醒、拒绝循环等待、报告汇总、父级取消级联；**不采用**：Bevy ECS 实现（AGENTS 禁止） |
| gemini-cli | `65067659da4d` | 低/相关（HITL 转发） | `packages/core/src/agents/{a2aUtils.ts,a2aUtils.test.ts,local-executor.ts,remote-invocation.ts}` | A2A 任务状态含 `input-required/auth-required`；本地子代理 `onWaitingForConfirmation` 与确认覆盖（子代理名字前缀）；远程代理调用默认要求确认 | TypeScript；单测 | **采用**：子代理审批需带来源标识并可转发给父级/控制者、输入等待状态显式；**不采用**：A2A 协议栈与远程代理模型 |
| system-prompts-leaks | `b805324127e6` | 参考语料 | `references/system-prompts-leaks/Anthropic/claude-code/*`（Agent teams、SendMessage、Teammate、permission、idle 描述） | 模型侧 team 协作约定、消息/审批/计划提示词；提示团队消息不可回答权限、状态消息不应伪造 | Prompt 快照；无源码 | **采用**：提示词与工具文案约束、不可信 teammate 数据提示；**不采用**：不把提示词当作运行时源码证据 |
| aider | `5dc9490bb35f` | 不相关 | 全仓检索无 team/teammate/mailbox/结构化审批协议 | — | Python | 已检查排除：无多 Agent 团队协议 |
| crush | `815e0190c71d` | 低/相关（权限/计划模式） | `internal/permission/*`、`internal/workspace/*`（PermissionGrant/Deny、PermissionMode）、plan agent | 权限请求/持久授权与 plan agent；无团队邮箱/成员协议 | Go；单测 | 已检查排除：无团队结构化协议；权限模式/计划边界可作概念参考 |
| openhands | `d013c64a6b05` | 低/相关（任务委派） | `src/types/agent-server/core/base/{action,observation}.ts`（`TaskAction`/`TaskObservation`） | 委派 action/observation 带 task_id/status；无团队邮箱/plan/permission 冒泡协议 | TypeScript/Python | 已检查排除：仅一次性委派，非持久团队协议 |
| goose | `bdaead165409` | 不相关（残留目录） | 已从 `scripts/agent-references.json` 移出；`references/goose` 残留目录无团队协议 | 远程 roam delegate / 批量子代理执行；无本地团队邮箱/结构化审批 | Rust | 已检查排除：不属于本地团队协作范围 |
| pi | `a6f957f279b5` | 不相关 | 全仓检索无 team/teammate/mailbox/结构化审批协议 | 最小 Harness/TUI/RPC/扩展；无团队协议 | TypeScript | 已检查排除 |

> 覆盖结论：17 个本地项目中，Qwen Code、Claude Code 文档、OpenClaude、Cline 提供最直接的 shutdown/plan approval/permission bubbling 证据；OpenCode 与 MiniMax Code 提供优先级/等待状态/计划审批语义；Codex/Grok Build/Rig/Gemini CLI 提供结构化权限/等待/取消原语；其余项目已逐项排除或仅作概念参考。

## 3. 网络检索记录

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-28 | 内置 `web_search` 检索 AgentScope team HITL/permission | 工具调用 | — | 返回 provider 鉴权/额度错误（Gemini CLI 个人版停用、模型额度/区域限制） | 改用 `curl.exe`/GitHub API/官方文档直接检索并保留证据 |
| 2026-12-28 | AgentScope 仓库/最新提交/团队与 HITL 源码 | `https://api.github.com/repos/agentscope-ai/agentscope`；`https://api.github.com/repos/agentscope-ai/agentscope/commits?per_page=1`；内容 API 读取提交 `a6a0774a7721` 的 `src/agentscope/app/_service/_projectors/_subagent_hitl.py`、`src/agentscope/app/_tool/_team_say.py`、`src/agentscope/app/middleware/_team_member_middleware.py`、`src/agentscope/app/_service/_session_permissions.py`、`src/agentscope/permission/_decision.py`、`src/agentscope/app/channel/_approval.py` | 2026-12-28；stars 38,108；Apache-2.0；提交 `a6a0774a7721` | 成员是独立 Session；`SubagentHitlProjector` 把 worker 的 `ASKING` 工具调用镜像到 leader session 供 leader UI 审批，权威状态在 worker，镜像按 `(worker_session_id, reply_id, request_id)` 去重、不设 TTL、重连可恢复；`TeamSay` 通过 message bus 投递 `HintBlock` `<team-message from="…">`；权限决策区分 ASK/AUTO/BYPASS、`bypass_immune`、显式 ASK 规则；channel approval token 绑定 session 命名空间 | 采用“人类审批卡镜像到 lead + 权威状态在 worker + request_id 关联 + 不设短 TTL/显式过期策略”；不采用 Redis/多进程运行时 |
| 2026-12-28 | AgentScope Agent Team 官方文档 | `https://docs.agentscope.io/latest/en/deploy/agent-team`（版本 2.0.14dev，页面修改 2026-12-08） | 2.0.14dev | Leader 通过 `TeamCreate`/`AgentCreate`/`TeamSay`/`TeamDelete` 管理；worker 并发独立 session/事件流；Team message 以 `<team-message>` HintBlock 注入；`SubAgentTemplate` 控制 worker 权限/上下文；默认共享 lead 权限 | 采用命名/成员即 Session/消息信封/角色权限模板思想；不采用固定四个工具或 Web UI 细节 |
| 2026-12-28 | Claude Code Agent Teams 官方文档 | `https://code.claude.com/docs/en/agent-teams` 与 Markdown `.md` | 2026-12-28 访问 | 计划模式 teammate 完成后向 lead 发送 plan approval request；默认自动批准但在用户改过 teammate 权限模式时由 lead 审查；lead 发送 shutdown request，teammate 可批准或带理由拒绝，关闭可能较慢；teammate 权限提示出现在 lead 会话由用户批准；团队消息（含结构化协议消息）不能代替用户回答权限提示；来自其他代理的“已批准”声明属于不可信输入；team 共享任务列表；无嵌套团队 | 采用“权限由 lead 会话的人类 controller 处理”“消息不能批准权限”“shutdown 支持拒绝/较慢”“计划审批必须有人/lead 审查”；不采用自动批准策略与 tmux/实验语义 |
| 2026-12-28 | OpenAI Agents SDK Human-in-the-loop 文档 | `https://openai.github.io/openai-agents-python/human_in_the_loop/`；仓库 `openai/openai-agents-python` head `d5880694c1e9` | stars 31,624；MIT；2026-12-28 | `needs_approval` 标记工具；审批中断是 **run-wide**，嵌套 `Agent.as_tool()` 与 handoff 内的审批也在外层 `RunState` 呈现；`RunState` 可序列化、`approve/reject` 后恢复；sticky 决策按 agent/tool/identity 作用域；参数畸形/不可解析时 fail closed 转人工；未解决中断会再次暂停 | 采用“审批作用域提升到父/外层 run + 可恢复状态 + fail closed 参数校验 + 审批决策不跨作用域滥用”；不采用把 RunState 作为团队消息替代品 |
| 2026-12-28 | LangGraph Interrupts 文档 | `https://docs.langchain.com/oss/python/langgraph/interrupts` / `.md`（页面修改 2026-12-14；仓库 `langchain-ai/langgraph` head `b792412387b6`） | stars 46,906；MIT；2026-12 | `interrupt()` 在任意节点暂停，持久化 checkpointer + `thread_id` 游标，`Command(resume=...)` 恢复；支持 typed `response_schema`、多个 interrupt 配对、approve/reject/review-edit；恢复会重放节点前缀，要求副作用幂等 | 采用“审批等待/恢复必须有稳定关联 ID 与幂等状态机、超时/取消显式、响应类型化”；不采用图运行时与 checkpointer |
| 2026-12-28 | PydanticAI Deferred Tools / Approval Reviewer 文档 | `https://ai.pydantic.dev/deferred-tools/`；仓库 `pydantic/pydantic-ai` head `b5424bc19479`；`docs/deferred-tools.md`、`docs/harness/approval-reviewer.md` | stars 21,985；MIT；2026-12-28 | 工具可返回审批/外部执行 deferral；可内联 handler 解决、或结束 run 返回 `DeferredToolRequests` 后由调用方恢复；未解决的调用可冒泡到外层；`answered_by` 记录审批人且客户端回传时净化；每类 pending call 标明 approval/question/external | 采用“部分解决/未解决上浮、审批人归属审计、响应类型区分”；不采用 Python run 暂停模型 |
| 2026-12-28 | Microsoft Agent Framework 用户审批 ADR | `https://github.com/microsoft/agent-framework`；`docs/decisions/0006-userapproval.md`、`docs/decisions/0049-dotnet-unanswered-tool-approvals.md`；head `e643cf85e1fe` | stars 527；MIT；ADR-0006 2025-09-12；ADR-0049 2026-10-02 | 审批建模为 `ApprovalRequestContent`/`ApprovalResponseContent`，可跨远程调用在 run 结束后由调用方恢复；不回调用户端 callback 难以暂停远程 Agent；未回答的审批在下次 run 必须自动拒绝，绝不能默认允许；需保留重试/防伪造/幂等边界 | 采用“审批响应缺失必须 fail closed（拒绝/过期）、请求与响应分离、重试不能绕过”、避免 callback 深嵌不可暂停；不采用 .NET Content 类型 |
| 2026-12-28 | Mastra Suspend & Resume / HITL 文档 | `https://mastra.ai/docs/workflows/suspend-and-resume`；仓库 `mastra-ai/mastra` head `8225f288001c`；`docs/src/content/en/docs/workflows/suspend-and-resume.mdx` | stars 30,401；2026-12-28 | `suspend()` 保存快照并可附 `suspendData`；`resume(step, resumeData)` 恢复；嵌套工作流/foreach 有稳定路径；从存储恢复 suspended runs 有 reader；HITL 工作流用 resumeData 驱动审批 | 采用“请求状态持久化 + 恢复路径/过期/显式审批数据”；不采用其工作流引擎 |
| 2026-12-28 | rig-core 最新仓库/子代理实现 | `https://api.github.com/repos/0xPlaygrounds/rig`；本地 `references/rig/plugins/rig-basics/src/subagents*` | 最新 `9c6b251045f5`（2026-12-28）；本地 `96958b725c2c`；stars 9,566；MIT | `task`/`message`/`wait`；保存 `Awaiting` 请求；外部 steering 唤醒等待；拒绝等待循环/死锁；子代理结束报告聚合；父级停止级联 | 采用“等待可取消/外部事件唤醒、拒绝循环等待、报告聚合”语义；不采用 Bevy ECS |
| 2026-12-28 | 论文核对 | `https://arxiv.org/abs/2503.13657`、`https://arxiv.org/abs/2407.01502`、`https://arxiv.org/abs/2402.14034`、`https://arxiv.org/abs/2503.18813`、`https://arxiv.org/abs/2309.02427` | 2025/2024/2024/2025/2023 | 核对标题、作者、年份（见 §5） | 理论映射 |

## 4. 外部 Agent 框架对比

至少对比 3 个本地 `references/` 之外的项目；本表覆盖 7 个直接相关框架，并在表后记录候选池其余项目的排除理由。所有候选权重相同。

| 框架/项目 | 版本/提交 | 架构与机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 的适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `a6a0774a7721`（2026-12-28，38,108 stars，Apache-2.0） | Agent Team：成员即独立 Session；message bus → recipient inbox → wakeup；`SubagentHitlProjector` 把 worker 的 `ASKING` 确认镜像到 leader session，leader UI 解决、worker 权威状态恢复；权限引擎支持 ASK/AUTO/BYPASS 与显式规则 | Python；Redis 可选；pytest；HITL/permission 测试 | 与本项目“lead 会话 + 队员独立 session + 人类审批”最接近；明确权威状态与镜像分离、request_id 关联/去重 | 多进程/Redis/Web UI 体系重；引入 Python 运行时不可取 | **高**：吸收 HITL 镜像/request_id/不设短 TTL/重连恢复语义，落到 `team_requests` + lead approval 通道 |
| OpenAI Agents SDK | `d5880694c1e9`（31,624 stars，MIT） | `needs_approval` + run-wide interruptions；嵌套 `Agent.as_tool()` 审批上浮到外层 `RunState`；approve/reject/resume；sticky 决策按作用域 | Python；Pydantic；Runner/RunState | 审批作用域提升到外层 run、参数不可解析时 fail closed、持久化 RunState、未解决中断再次暂停 | 面向单 run/tool 审批，无团队邮箱/计划审批/关闭 handshake | **中高**：采用“审批作用域提升到 lead + 失败关闭 + 可恢复/幂等”原则；不引入其运行时 |
| LangGraph | `b792412387b6`（46,906 stars，MIT） | `interrupt()` 任意节点暂停 + checkpointer + `thread_id` + `Command(resume=...)`；typed `response_schema`；多 interrupt 配对；approval/review/edit 模式 | Python；checkpointer 存储；pytest | 暂停/恢复状态机清晰、响应类型化、恢复幂等规则明确 | 图编排/checkpointer 与本项目 AgentRun/SQLite 事件模型不同；不提供团队消息总线 | **中**：吸收“请求 ID + 显式响应 schema + 超时/取消 + 恢复幂等”；不引入图运行时 |
| PydanticAI | `b5424bc19479`（21,985 stars，MIT） | Deferred tools（approval/external/question）；inline handler 或结束 run 返回 `DeferredToolRequests`；未解决调用冒泡；`answered_by` 审计；durable execution 支持暂停等待 | Python；Pydantic；approval reviewer | 部分解决/上浮、审批人审计、外部 run 恢复、类型化 deferral | Python 运行时；deferred run 与本地团队 worker 模型不同 | **中高**：采用“请求类型区分 + 部分解决 + 审批人/来源审计 + 未解决上浮/失败关闭” |
| Microsoft Agent Framework | `e643cf85e1fe`（527 stars，MIT） | Agents + Workflows + AgentSession；`ApprovalRequestContent`/`ApprovalResponseContent` 可在 run 结束后恢复；ADR-0049 未回答问题下次 run 自动拒绝；工具审批中间件/状态 | .NET/Python/Go；Azure/Foundry 生态 | 审批请求/响应类型化、跨远程 Agent 可暂停/恢复、缺答复 fail closed、重试防伪造 | 生态偏 Azure/多语言，不提供本地团队邮箱 | **中高**：采用“审批缺答复自动拒绝、请求/响应分离、跨 agent 不默认放行”原则 |
| Mastra | `8225f288001c`（30,401 stars） | Workflows `suspend()`/`resume()`，快照持久化，`resumeSchema`/`suspendData`，嵌套路径与恢复 reader；HITL 审批 | TypeScript；存储适配器 | 快照/恢复路径清晰，审批数据与 suspend 数据分离，支持恢复 | 工作流引擎抽象与本项目不同；许可声明 `NOASSERTION` 需额外核对；不引入其运行时 | **中**：采用“请求快照 + 显式过期 + 恢复边界”；不采用其工作流 |
| rig-core | 最新 `9c6b251045f5`（9,566 stars，MIT）；本地 `96958b725c2c` | Subagents `task`/`message`/`wait`；`Awaiting` 保存请求、父级停止级联、拒绝死锁等待、报告聚合 | Rust + Bevy ECS/rig-harness | Rust 生态直接可借鉴的消息/等待/取消语义与协议测试 | Bevy ECS 运行时（AGENTS 禁止）；无团队权限冒泡/计划审批 | **中高**：只吸收领域协议语义，不复制实现 |

候选池其余项目排除理由（均已核对项目定位/公开文档，不以模型记忆代替核对）：

- **Semantic Kernel**：已被 Microsoft Agent Framework 承继/整合，MAF 已覆盖其 Agent/Workflow/HITL 设计；不单独引入或重复对比旧运行时。
- **CrewAI**：Crew = agents + tasks + sequential/hierarchical process，强项是固定流程任务编排；没有 `references/` 仓库级可复用 Rust 运行时，其 human input/approval 语义可由本方案 `team_requests` 表达，不作为协议实现依赖。
- **LlamaIndex / Haystack**：以 RAG/检索与管线编排为核心，团队权限/关闭/计划审批协议不是其目标能力；不相关性高，排除。
- **AutoGen**：已被 Microsoft Agent Framework 整合；其对话协议思想已通过 MAF/OpenAI Agents SDK/LangGraph 的 HITL 机制覆盖。

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Why Do Multi-Agent LLM Systems Fail?（arXiv:2503.13657） | Cemri 等，2025 | 多代理失败多源于规格不清、成员错位、验证不足、协调/终止失效；需要明确的状态与验证边界 | 显式 `pending/approved/rejected/expired/cancelled` 请求状态；shutdown 可拒绝/超时强制；计划审批必须经审查；消息种类/优先级明确；超时/取消 fail closed | 该文是失败分类/评测研究，不提供直接协议 API；具体阈值由本项目配置化 |
| AI Agents That Matter（arXiv:2407.01502） | Kapoor 等，2024 | 复杂多代理框架会显著增加成本，必须按成本-正确率评估 | 协议消息与计划内容受 `team.max_message_chars` 限制；审批/关闭不产生额外 lead 模型 turn（响应通过 oneshot 返回）；默认配置保守并受 `team.max_model_calls` 约束 | 不提供具体协议/参数；阈值需经验与后续评测 |
| AgentScope（arXiv:2402.14034） | Gao 等，2024 | 多代理平台需要消息/会话隔离、消息总线、故障容错与可观测 | 成员保持独立 Session/事件流；`team_messages` 为持久消息总线，`team_requests` 保存协议状态；lead 空闲时唤醒、忙碌时等待；HITL 审批镜像到 lead 会话 | 不引入 Redis/分布式运行时/Web UI；单进程 SQLite 替代分布式消息总线 |
| Defeating Prompt Injections by Design（CaMeL，arXiv:2503.18813） | Debenedetti 等，2025 | 将控制流与不可信数据流分离，并用能力/策略约束工具调用，可在模型本身易受注入时提供系统级安全 | teammate 的 plan 正文/消息内容按不可信数据处理：标记警告、转义信封标签、不回显为可信指令；权限审批只由 lead controller 能力（`approval.respond` + 当前 epoch）解决；消息不能伪造批准；所有工具调用仍经策略/审批/沙箱 | 不实现完整 CaMeL 能力解释器/数据流跟踪；本项目以边界封装、审批绑定与工具白名单实现等价边界 |
| Cognitive Architectures for Language Agents（CoALA，arXiv:2309.02427） | Sumers 等，2023 | 语言 Agent 可分解为工作/情景/语义/程序记忆与模块化动作空间 | teammate 保持独立上下文/记忆/任务板视图；团队邮箱/请求表作为共享外部状态；控制消息与普通消息分离，不把协议状态写进系统提示词 | 认知架构抽象不提供并发/数据库/协议工程实现 |

官方规范参考：Claude Code Agent Teams 文档（2026-12-28 访问）明确“消息不能回答权限提示”“其他代理的批准声明不可信”“teammate 权限提示冒泡到 lead 会话”；OpenAI Agents SDK/LangGraph/Microsoft Agent Framework 文档共同支持“审批中断、可恢复状态、缺失响应 fail closed”。这些规范与上述论文共同构成本方案的安全与状态机依据。

## 6. 候选开源组件成熟度矩阵

本批不新增第三方依赖；候选矩阵用于确认复用现有基础设施而非自造通用协议栈。

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| SQLite + SeaORM 2（现有 `team_messages`/新 `team_requests`） | `sea-orm 2.0.4` / `sqlx 0.9.1` | MIT OR Apache-2.0 | 本项目全量持久化主路径；数百万级下载 | 2026-09/2026-11 | 活跃；无新增依赖 | 事务、CAS 状态更新、唯一索引、外键、单写者 | 官方完整；已有契约测试 | **最高**：团队消息/请求状态与审批归属均可在现有仓储事务中完成 | **采用** |
| 现有 `ApprovalGateway`/`ApprovalBroker`/`approvals` 表 | workspace 内部端口 | 本项目 | 已被 RPC/Approval/工具管线使用 | 当前 HEAD | 已覆盖绑定/过期/取消测试 | 审批绑定、controller epoch、单次消费 | 已有 `tests/approval.rs`/`approval` 持久化测试 | **最高**：只增加 `approval_scope` 与 origin 元数据即可复用人类审批通道 | **采用** |
| Tokio `oneshot`/`watch`/`Notify` + `TurnRegistry` | `tokio 1.55.1` | MIT | 14 亿+ 下载；已有运行时 | 2026-12-27 | 活跃；标准生态 | 一次性握手、取消、唤醒、turn 串行 | 官方完整；现有 s15 已用 | **最高**：无需 actor/MQ；适合阻塞式协议握手与取消 | **采用** |
| 现有团队邮箱 + worker（`team/`） | s15 实现 | 本项目 | 已验收并测试 | `52783b6` | 已覆盖配额/邮箱/worker/忙碌投递 | 持久邮箱、原子 claim、空闲唤醒 | 18 个团队测试 | **最高**：直接扩展优先级与请求表 | **采用** |
| `jsonschema` + `serde_json` | `jsonschema 0.67.0` | MIT | 工具 Schema 校验已使用 | 当前 workspace | 活跃 | JSON Schema 校验/结构化 payload | 已有工具 Schema 测试 | **高**：工具参数与计划 payload 复用现有校验 | **采用** |
| Redis/NATS/MQTT 消息中间件 | 未选 | — | 生产广泛但需外部服务 | — | 运维/进程依赖 | 跨进程队列/发布订阅 | 完整 | **低**：本地单进程 SQLite 已满足；引入 broker 增加部署复杂度与双真相源 | **不采用**（保留未来多进程边界） |
| Actor 框架（`ractor`/`kameo`/`actix`） | `ractor 0.16.6`/`kameo 0.22.2`/`actix 0.13.6` | MIT/Apache | 下载量高 | 2026-11/07/12 | 活跃 | actor 生命周期/监督；不提供团队协议/SQLite 状态 | 完整 | **低**：与 Tokio + `TurnRegistry` 并发模型重复 | **不采用** |
| MCP Elicitation / A2A | `rmcp 3.17.0`（现有） | Apache/MIT | 官方 SDK | 当前 workspace | 活跃 | MCP 用于工具/资源/采样；A2A 用于远程 Agent 任务 | 官方完整 | **低/不相关**：团队内部协议不应绑定外部 MCP/A2A 类型，避免泄漏进领域模型 | **不采用**（仅保留协议适配边界） |

> 结论：持久化与审批复用现有 SeaORM/SQLite、`ApprovalGateway`/`ApprovalBroker`、Tokio 同步原语与团队邮箱；自研边界仅限团队协议状态机、请求表映射、工具与提示词适配，不重复实现数据库事务、审批通道、消息队列或 Agent 循环。

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：持久请求表 + 两个阻塞式握手 + 优先级分层 + 人类审批冒泡**
   - 消息：`team_messages.priority`（`Control=0 > Lead=1 > Peer=2`）；`claim_pending_messages` 只领取当前最高优先级层，层内 FIFO；新增 `shutdown_request`/`plan_approval_request` 协议消息；信封防标签注入。
   - 请求：新增 `team_requests`（`id`、`team_id`、`kind`、`requester/target session+name`、`status`、`payload`、`resolution`、`created_at_ms`、`expires_at_ms`、`resolved_at_ms`），仓储事务实现“同目标同类型唯一 pending”“原子状态迁移”“过期拒绝”。请求记录使用 `<teammate-message>`/工具结果承载，结构化响应通过工具调用直接返回给等待方，不额外注入无意义消息。
   - shutdown：`shutdown_teammate(to, reason?)`（lead-only）创建请求、发送最高优先级 `shutdown_request` 并阻塞等待 teammate `shutdown_response(request_id, approve, reason?)`，默认宽限 `team.shutdown_grace_ms=30000`；批准后 teammate 完成当前 turn 优雅退出（新增终态 `Stopped`），拒绝必须带原因并继续工作，超时/取消 fail closed 并强制停止 teammate；返回结构化结果给 lead。
   - plan approval：`submit_plan(plan, summary?)`（teammate-only）创建请求、发送最高优先级 `plan_approval_request`（含 `request_id` 与不可信 plan 提示）并阻塞等待 lead `plan_approval_response(request_id, approve, feedback?)`；批准后工具返回批准并继续，拒绝返回 feedback 供修订后重新提交；默认超时 `team.plan_approval_timeout_ms=600000`，取消/超时 fail closed；同一 teammate 同时只允许一个 pending 计划请求。
   - 权限冒泡：`ApprovalGateway` 增加 `ApprovalScope` 端口方法；`TeamApprovalGateway`（仅 teammate 循环装配，受 `team.permission_bubbling` 控制）将审批归属改为 lead 会话，`ToolExecutor` 把 `ApprovalRecord`/`ApprovalRequested`/`ApprovalResolved` 写到 lead 会话并记录 origin session/label，`ApprovalBroker`/`approval.respond` 继续按 lead controller epoch 校验；teammate 自身与任何团队消息都无法解析审批；超时/取消返回 fail closed。
   - 配置：新增 3 条 `team.*`（总数 104）；工具新增 4 个（内置工具 34 → 38）；`PROTOCOL_VERSION` 不变（无 DTO schema 变更）。
   - 代价：阻塞握手会占用等待方 turn；需新增请求表/端口/工具与较多契约测试；不支持进程重启后等待中的协议请求自动恢复（重启后请求视为失效/过期）。
2. **方案 B：异步邮箱式协议（Qwen/OpenClaude 形态）**
   - `shutdown_teammate`/`submit_plan` 立即返回 `request_id`；响应以 `shutdown_response`/`plan_approval_response` 消息回到请求方邮箱；后台计时器在超时后强制结束。
   - 优势：不阻塞请求方 turn，最贴近部分参考 Agent 的非阻塞通信；代价：需要后台过期任务、额外消息状态、lead/teammate 对响应消息的消费与去重；计划审批无法在工具层面强制“批准前不执行”，除非再加策略守卫；进程重启恢复语义更复杂。
3. **方案 C：复用 `send_message` 结构化 JSON（OpenClaude legacy 形态）**
   - 不新增控制工具，扩展 `send_message` 的 `message` 为普通文本或带 `type` 的结构化对象（shutdown/plan response 等）；校验与路由在管理器内分派。
   - 优势：工具面最小；代价：模型容易把结构化字段误用于普通报告，非法状态可表达（例如 teammate 发起 shutdown），需要自由文本/JSON 解析与较多运行时错误分支；Qwen 已明确指出该设计缺点并拆成专用工具。
4. **方案 D：仅做消息优先级 + 权限冒泡，shutdown/plan approval 延后**
   - 范围小、交付快；但不能完成 s16 结构化团队协议验收，不推荐。

### 7.2 推荐方案

- 推荐：**方案 A**（阻塞式握手 + 持久请求表 + 优先级分层 + 人类审批冒泡）。
- 理由：
  1. 直接吸收 Claude Code/Qwen/OpenClaw/AgentScope 最核心的协议语义：控制消息优先、shutdown 可拒绝且可强制超时、plan approval 需明确审查、权限提示冒泡到 lead 的人类审批通道。
  2. 用“专用角色工具 + 数据库请求状态 + 一次性 oneshot”避免非法状态可表达与自由文本解析；审批失败/超时/取消全部 fail closed，符合 MAF ADR-0049、OpenAI Agents SDK 与 CaMeL 的安全原则。
  3. 复用现有 SQLite/SeaORM、`ApprovalGateway`/`ApprovalBroker`、`TurnRegistry` 与邮箱，不引入新依赖、不复制第三方代码。
- 默认选择/配置：`team.permission_bubbling=true`、`team.shutdown_grace_ms=30000`、`team.plan_approval_timeout_ms=600000`、`team.max_message_chars` 同时约束协议 payload；新增 `Stopped` 成员状态用于协作式关闭。
- 放弃其他方案的原因：B 的后台过期/消息状态与弱门禁增加复杂度；C 的非法状态可表达与解析脆弱；D 不满足 s16 完整目标。
- 自研边界：团队协议状态机、请求表映射、审批 scope 适配与工具/提示词适配；不实现数据库事务、审批代理、消息队列、Agent 循环等已有基础设施。

## 8. 用户确认

- 确认方式：已尝试调用选项式 `message_user__request_user_input` 工具提交 3 组选项（协议实现/权限冒泡/计划审批），工具返回 `request_user_input is unavailable in Default mode`；按 `AGENTS.md` 第 9 节与 Skill 规则记录无法询问原因。
- 确认结果：**无法使用选项工具，按推荐方案 A 实施**——阻塞握手 + `team_requests` + 优先级分层 + 仅 lead 人类 controller 审批权限 + `submit_plan` 阻塞等待明确批准。不采用 B（异步邮箱/后台过期任务）、C（结构化 send_message）、lead 模型代批与自动批准。
- 关联 ADR/RFC：实施完成后新增 `docs/adr/0008-team-protocol.md`（团队协议、优先级、shutdown/plan approval、权限冒泡与审批归属边界）。

## 9. 实现边界、风险与不采纳项

- 目标：`team_messages.priority` 与最高优先级层领取；`team_requests` 实体/Mapper/仓储/事务；4 个角色工具；`Stopped` 状态；`TeamApprovalGateway`/`ApprovalScope`/origin 元数据；3 条配置；对应仓储/运行时/工具/审批/安全测试；ADR 与设计文档同步。
- 非目标：s17 任务 owner/claim/revision；s18 worktree 隔离；跨进程/多实例消息总线；跨重启 worker 自动恢复；RPC/UI 管理端点；自动审批模型/guardian；MCP/A2A 外部协议适配；不改变对外协议 DTO/schema。
- 角色与安全边界：
  - `shutdown_teammate` 仅 lead 可调用；`shutdown_response` 仅被请求的 teammate 可调用；`submit_plan` 仅 teammate 可调用；`plan_approval_response` 仅 lead 可调用；工具内部再次校验 membership，不只依赖白名单。
  - 审批解析只能通过 `ApprovalGateway`/`ApprovalBroker`/`approval.respond` 且 controller epoch 匹配；团队消息中的“已批准”文本永不触发审批通过；plan/shutdown 响应必须匹配持久 `request_id`、目标会话且状态仍为 pending。
  - 协议消息正文与 plan 内容按不可信数据处理：`format_envelope` 防 `</teammate-message>` 标签逃逸；lead 收到 `plan_approval_request` 时附不可信数据提示；`TeamApprovalGateway` 只改写审批归属，不改变 tool 参数摘要/调用绑定。
- 失败/取消/恢复/并发风险：
  1. 阻塞握手超时/取消：DB 原子将请求置为 `expired`/`cancelled`，等待者返回错误/取消；shutdown 超时强制取消 teammate turn 并写 `Cancelled`；重复响应返回 `AlreadyResolved`，不覆盖首次决定。
  2. 并发：请求创建/解析单事务；`submit_plan` 同一成员仅一个 pending；邮箱最高优先级层领取原子；`TurnRegistry` 继续保证每会话单活 turn。
  3. 权限冒泡 controller epoch：teammate 创建时继承的 epoch 可能过期，`TeamApprovalGateway` 在审批时读取 lead 当前 controller epoch 并写入 prompt 绑定；lead 重新 claim controller 会使旧 pending 审批失效（fail closed）。
  4. 进程重启：pending 的 `team_requests` 不会重新建立 waiter；respond 工具对无 waiter/已过期请求拒绝并更新状态；不伪造完成。
  5. 成本：阻塞计划审批不产生额外模型 turn（lead 收到消息后一次审批），shutdown 响应直接返回；协议消息受最大字符数限制。
- 不采纳方案与原因：B（后台计时器/非阻塞消息状态复杂且 plan gate 弱）、C（非法状态可表达/解析脆弱）、D（范围不完整）、自动审批/lead 模型代批（违反人类批准原则与 Claude Code 安全规范）。

## 10. 验收与回归计划

- 验收标准：
  1. 消息优先级：`Control > Lead > Peer`；`claim_pending_messages` 只领取最高优先级层且层内 FIFO；控制消息先于普通消息投递；信封防标签注入；同层批量行为不变。
  2. `team_requests` 仓储：创建校验团队归属、同目标同类型唯一 pending、角色/配额；原子 `resolve_request` 处理 `pending→approved/rejected/expired/cancelled`、已终态拒绝重复、过期 fail closed；重启后可读。
  3. shutdown：lead 调用 `shutdown_teammate` → teammate 收到高优先级请求 → `shutdown_response` 批准后优雅停止（`Stopped`）；拒绝带原因继续工作；超时/取消强制取消 teammate turn；非 lead/非目标/重复响应/未知请求被拒绝；shutdown 期间 lead 可正常收到最终结果或超时结果。
  4. plan approval：teammate 调用 `submit_plan` 阻塞；lead 收到不可信 plan 提示并调用 `plan_approval_response` 批准/拒绝；批准后工具返回并继续，拒绝带 feedback；超时/取消/重复/错角色/已过期请求均拒绝；同一成员不可并发多个 pending 计划请求。
  5. 权限冒泡：teammate 触发 `Ask` 工具时，`ApprovalRecord`/`ApprovalRequested`/`ApprovalResolved` 归属 lead 会话且带 origin；`ApprovalBroker` 以 lead 当前 controller epoch 绑定，teammate/peer/lead 模型消息无法解析；lead `approval.respond` Allow 后工具执行、Deny/超时/取消后工具不执行且返回拒绝/失败；`team.permission_bubbling=false` 时保持旧归属。
  6. 装配/策略/配置：4 个新工具按角色注册并在默认策略中配置（`shutdown_teammate` Ask，其余 Allow）；teammate 白名单排除 lead-only 工具；subagent 白名单排除全部团队工具；3 条新配置进入 baseline 与 `RuntimeConfig`（总数 104）。
  7. 文档：新增 `docs/adr/0008-team-protocol.md`；更新设计文档 05/07/10/12/14/README、调研记录与组件实证清单；`cargo xtask schema --check` 通过（无 schema 变更）。
- 测试层级：
  - 白盒 `src/testing/team.rs`：优先级映射/领取顺序、请求状态字符串往返、协议信封转义与不可信提示、审批 scope 映射。
  - 仓储 `tests/team_persistence.rs` 或 `tests/team_protocol_persistence.rs`：`team_requests` 唯一 pending/CAS 状态/过期/重开持久化；`team_messages.priority` 分层领取。
  - 运行时 `tests/team_runtime.rs` / `tests/team_protocol.rs`：shutdown 批准/拒绝/超时/取消/重复、plan 批准/拒绝/超时/取消、lead 忙碌时计划请求排队、worker 优雅停止、并发边界。
  - 工具 `tests/team_tools.rs`：4 工具注册/策略/角色隔离/参数校验/禁用不注册/teammate 白名单。
  - 审批 `tests/team_approval.rs`：真实 `ApprovalBroker` + `TeamApprovalGateway` 的 lead session 绑定、origin 记录/事件、Allow/Deny/错误 epoch/错误 session/超时。
- 门禁：`cargo fmt --all`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline`、`cargo xtask schema --check`、`cargo xtask check`、`cargo doc --workspace --no-deps --offline`、`git diff --check`；生产文件 ≤400 行、测试 ≤500 行、函数 ≤50 行。提交与推送在用户验收之后执行。

## 11. 实施结果（2026-12-28，待用户验收）

- 实现清单：
  - 数据与协议：`team_messages.priority`（`Control > Lead > Peer`）、`team_requests` 表（实体/Mapper/`TeamRequestRepository`/`SqliteTeamRequestRepository`，`Repositories.team_requests`）、`TeamRequestKind`/`TeamRequestStatus`/`TeamRequestInsert`/`TeamRequestResolution`、`TeamMessagePriority`、`TeamMemberStatus::Stopped`、`TeamMessageKind::{ShutdownRequest,PlanApprovalRequest}`；`approvals` 表新增 `origin_session_id`/`origin_label`。
  - 运行时：`harness/team/` 新增 `shutdown.rs`、`plan.rs`、`requests.rs`、`manager_ops.rs`、`approval.rs`；`TeamManager` 新增阻塞式 `request_shutdown`/`respond_shutdown`/`submit_plan`/`resolve_plan`；`shutdown` 无等待者残留请求 fail closed；`TeamApprovalGateway` 按 `team.permission_bubbling` 注入并读取 lead 当前 controller epoch。
  - 工具与策略：`tools/team/{shutdown_teammate,shutdown_response,submit_plan,plan_approval_response}.rs`（内置工具 34 → 38）；默认策略 `shutdown_teammate` 为 Ask，其余为 Allow；teammate 白名单排除 `shutdown_teammate`/`plan_approval_response`，subagent 白名单排除全部团队工具。
  - 配置与迁移：`team.permission_bubbling`、`team.shutdown_grace_ms`、`team.plan_approval_timeout_ms` 进入 `config_system`、`RuntimeConfig`、`HarnessSettings::validate` 与 `seeds/team.rs`（配置总数 101 → 104）；baseline `team.rs` 增加 `priority` 列与 `team_requests` 表/索引。
  - 文档：新增 `docs/adr/0008-team-protocol.md`；同步 `docs/adr/README.md`、设计文档 05/07/10/12/14/README 与 `docs/standards/agent-verified-components.md`。
- 测试结果：
  - 新增 `tests/team_protocol_persistence.rs`（2）、`tests/team_protocol_shutdown.rs`（4）、`tests/team_protocol_plan.rs`（3）、`tests/team_approval.rs`（2）、`tests/team_approval_local.rs`（1）；共享夹具 `tests/common/team_approval_support.rs` 与 `tests/common/team_support.rs` 扩展；更新 `src/testing/team.rs`、`tests/runtime_config.rs`、`tests/team_tools.rs`、`tests/team_persistence.rs`、`tests/team_coordination.rs`、`tests/persistence_ddd.rs`。
  - `cargo test --workspace --offline`：95 个测试套件全部通过（0 失败）。
- 门禁结果（2026-12-28）：
  - `cargo fmt --all` 通过；`cargo clippy --workspace --all-targets --offline -- -D warnings` 通过；`cargo xtask schema --check` 与 `cargo xtask check`（含 `cargo doc --workspace --no-deps`）通过；`git diff --check` 通过。
  - 规模检查通过：生产文件 ≤400 行（`shutdown.rs` 396 行）、测试文件 ≤500 行（拆分后最大 `team_protocol_persistence.rs` 348 行）。
- 未纳入本批（保持非目标）：s17 任务 owner/claim/revision、s18 worktree 隔离、跨进程消息总线与跨重启等待恢复、RPC/UI 管理端点、对外协议 DTO/schema 变更。
