# 16 核心 Harness 缺口审计与补齐方案

> 状态：已接受并实施 P0（2026-12-29，用户接受并要求一次完成全部批次；P1 见 §4）
> 审计依据：`docs/research/20261229-harness-core-gap-audit.md`
> 原则：先补齐运行时装配、作用域配置、上下文工程与事件流基础设施，再逐组件加深能力；每个工作包独立调研/ADR/验收。

## 1. 目标与非目标

目标：把 18 个核心 Harness 组件从“可运行最小实现”提升为“统一组合根、可配置、可扩展、可观测、可交互”的工业级运行时，真正支撑 code/work/design/team 多模式与 TUI/桌面/SDK 客户端。

非目标（本方案不覆盖）：云端多租户、多进程分布式调度、WASM/动态 ABI 插件、UI 页面实现本身、模型推理引擎。

## 2. 当前核心问题（来自审计）

1. **装配分叉**：`StateMachineAgentLoop::new` 自建默认运行时且硬编码 `FileSkillCatalog::user_default()`；`from_harness` 才用 Harness 端口；background/cron/team/subagent 注入 turn 各自 `AgentLoopDeps` + `new`；`Harness.agents` 未接入生产链路。
2. **模式与作用域未生效**：`ModeCapabilityPack` 仅协议/插件定义；`Session` 无 mode/agent_profile；`EffectiveScope` 仅配置 CLI 与健康检查使用；turn 不解析项目/模式/Agent/Session 级配置覆盖。
3. **上下文工程薄**：无 AGENTS.md/CLAUDE.md、无环境/git/todo/plan/文件状态片段；压缩后不恢复；系统提示词/工具/技能与模式不联动。
4. **交互闭环缺失**：`turn.start` 同步阻塞；单连接顺序处理；无 `event.subscribe` 与流式 delta 事件；审批/取消必须另开连接；慢消费者语义仅在标准文档。
5. **治理不可配置**：Policy 固定 `default_code_rules()`，无配置化规则/权限模式/审批记忆；Hooks 仅进程内 AuditHook；Todo 无状态；Skill 忽略 `allowed-tools`/`metadata`；子代理审批不冒泡父会话。

## 3. P0 工作包

### WP-1 统一运行时组合根与全端口注入
- 目标：全仓只有一条 AgentLoop 装配路径；所有端口可替换；注入 turn 与普通 turn 使用同一套端口。
- 设计要点（实施前出 ADR）：
  - `AgentLoopDeps` 扩展或引入 `AgentLoopFactory`/`AgentRuntime`，包含：repositories、provider、tools、policy、approvals、settings、hooks、context、estimator、budget_planner、prompt_cache、compaction、compaction_trigger、cost_recorder、budget、skills（`Arc<dyn SkillCatalog>`）、memory、clock、ids、telemetry、failure_classifier、recovery_policy；
  - `Harness` 提供 `build_loop()` 唯一工厂；`StateMachineAgentLoop::new` 移除隐式默认构造或改为私有，仅由工厂调用；删除 `DriverRuntime::build` 的重复默认装配；
  - background/cron/team/subagent 通知统一走该工厂（`Harness` 或注入的 factory 句柄）；
  - `AgentRegistry` 接入普通 turn（按 session/agent_profile 选择 Agent 定义）与 subagent/team worker；
  - `FileSkillCatalog` 作为注入的默认实现，不再在 loop 内 `user_default()` 硬编码。
- 验收：`rg "StateMachineAgentLoop::new"` 仅剩组合根内部；自定义 Context/Compaction/Telemetry/SkillCatalog/Memory 在普通 turn、后台唤醒、Cron、Team、Subagent 中均生效；全部既有测试通过。

### WP-2 会话模式 / Agent Profile / 作用域配置生效
- 目标：`code/work/design/team` 与 Agent Profile 成为会话级一等概念并驱动提示词、工具集、策略、模型与预算。
- 设计要点：
  - 协议与数据库（0.x 破坏性原地更新 baseline，`PROTOCOL_VERSION` 保持 `0.1.0`）：`Session`/`CreateSessionParams` 增加 `mode`、`agent_profile`（默认 `code`/`null`）；定义 mode 稳定常量/枚举与校验；event `session.created` payload 记录 mode；
  - `ModeCapabilityPack` 进入 Core 注册表（内置 code/work/design/team 包；可被插件补充）；包含提示词模板、默认工具集/白名单、策略预设、默认 Agent Profile、预算/压缩默认值；
  - 新增按 scope 解析的 `SessionSettingsResolver`：使用 `EffectiveScope { project_id, mode, agent_profile, session_id }` 解析 `ConfigService` 覆盖 + 模式/Agent 默认值，在 turn 开始产生不可变 `HarnessSettings` 快照（与配置热加载联动）；
  - turn 创建时按模式/Agent 过滤工具集（`ScopedToolRegistry`/`ToolSetProvider`）、选择系统提示词模板与 identity、应用策略预设；
  - 提供 RPC/CLI 查询可用模式与 Agent 列表；`AgentRegistry` 支持来自配置/插件/内置的 AgentDefinition。
- 验收：同进程两个不同 mode 会话并行执行时，使用不同提示词/工具白名单/策略/模型；项目/模式/Agent/会话级配置覆盖真实影响 turn；非法 mode/agent 明确拒绝；schema 同步。

### WP-3 项目指令、环境上下文与压缩后重建
- 目标：模型获得真实仓库约定、环境事实与当前工作状态，并在压缩后保持关键信息。
- 设计要点：
  - `ProjectInstructionsFragment`：参考 Codex/OpenCode 语义，向上发现 `AGENTS.override.md`/`AGENTS.md`/`CLAUDE.md`（优先级、项目根边界、显式大小预算、按目录去重、不可信标记、跳过超大文件、来源路径标注）；缓存与失效策略；用户级 `~/.opencreative/AGENTS.md` 可选；
  - `EnvironmentFragment`：cwd、平台、shell、日期、git 分支/脏状态摘要（超时/大小限额、失败降级）；
  - `TodoFragment`/`PlanFragment`：当前会话 Todo（WP-5 持久化）与计划状态注入；压缩后重注入；
  - Compaction 提示词约束：摘要只基于用户/助手对话，不重复抄写指令/环境，结构化保留目标、决策、文件、命令、未决问题；压缩后重新注入项目指令/环境/Todo/最近文件状态；
  - 所有片段纳入 `ContextAssembler` 预算估算与 prompt cache 稳定前缀排序。
- 验收：有/无 AGENTS.md 的会话提示词差异测试；超限截断/去重/路径标注测试；压缩后项目指令与 Todo 仍存在；预算不超限；cassette/Eval 场景更新。

### WP-4 事件流、异步 Turn 与交互闭环
- 目标：单 IPC 连接即可启动 turn、接收流式事件、响应审批并取消；慢消费者不拖垮 Core。
- 设计要点（协议破坏性变更，`PROTOCOL_VERSION` 保持 `0.1.0`，更新 schema/TS）：
  - `turn.start` 立即返回 `TurnHandle { run_id, turn_id }`（或拆分 `turn.start` 异步提交）；turn 在后台任务执行；请求 ID 多路复用允许同连接并发请求（`approval.respond`/`turn.cancel`）；
  - 新增 `event.subscribe`（游标补发 + 实时推送）与取消/水位语义：每订阅有界队列，慢消费者超过水位发送 `requires_snapshot`/断开，不阻塞 turn；
  - 事件扩展：`turn.started`、`model.delta`（文本/推理）、`tool_call.delta`、`tool.started/completed`、`approval.requested/resolved`、`context.compacted`、`turn.completed/failed/cancelled`、`session.updated` 等（持久事件与瞬时 delta 事件分层：delta 只推送不落库，关键事件落库）；
  - `LocalClient` 支持订阅流与并发请求；`CoreService`/IPC 每连接多路复用（请求处理并行、响应按关联 ID 返回）；
  - 子代理/团队审批统一冒泡到父/lead 会话事件流（复用/泛化 `TeamApprovalGateway`）。
- 验收：单连接集成测试完成「turn.start → 流式 delta → approval.respond → turn.completed」与「turn.start → turn.cancel」；慢订阅者不阻塞 Core 且重连游标/需快照语义正确；CLI/客户端兼容更新；事件序号连续与 schema 同步。

### WP-5 配置化 Permission/Hooks、持久化 Todo 与 Skill 完整化
- 目标：治理与扩展点可由用户/项目/模式配置并真实生效。
- 设计要点：
  - Permission：新增规则定义/覆盖（DB 配置或表）按 scope 合并；权限模式（`default`/`accept_edits`/`plan`/`bypass` 或等价）作为 session/mode 配置；`ApprovalDecision` 扩展“仅本次/本会话/始终允许（写规则）+ 拒绝”；审批 TTL 配置化；审批查询 RPC；策略解释输出；
  - Hooks：配置化命令 Hook（DB/settings：事件、matcher、command、timeout、cwd/env 白名单、blocking/observe、输出上限、脱敏、显式 opt-in），命令输出注入/阻断语义；事件扩展到 `PreCompact/PostCompact/SessionStart/SessionEnd/SubagentStart/SubagentStop`；Hook 管理 RPC/校验；
  - Todo：会话级 Todo 存储（表或事件投影）+ `todo_write` 写状态 + `todo.updated` 事件 + `todo.list` RPC + 上下文片段/压缩后重注入 + 状态校验；
  - Skill：完整映射 `agent-skills 0.4` Frontmatter（`allowed-tools`/`metadata`/`license`/`compatibility`）；按 skill 约束工具白名单/模型/模式；目录缓存与热刷新；附加资源（references/scripts）列举与读取；内置示例技能；`skill.list/load` RPC；加载来源 provenance。
- 验收：项目/模式级 allow/ask/deny 覆盖生效；权限模式与审批记忆可持久化；命令 Hook 阻断/注入/超时/脱敏测试；Todo 持久化且压缩后仍在上下文；Skill allowed-tools 未被授权时拒绝越权工具；全量门禁通过。

## 4. P1 组件加深（P0 完成后按需逐项调研实施）

| 优先级 | 组件 | 内容 |
|---|---|---|
| P1 | Subagent | fork 上下文/续聊/消息、worktree 隔离、审批冒泡、Profile 配置化、后台运行态持久化与重启恢复、模型/预算按子代理配置 |
| P1 | ContextCompact | 微压缩/tool-result 清理、结构化摘要与 schema、压缩后恢复、摘要模型独立配置、Pre/PostCompact Hook、压缩信息保留评测集 |
| P1 | Memory | 向量/语义检索适配（先评估 sqlite-vec/fastembed 等）、turn 后自动提炼与去重/冲突、召回多信号、`memory.*` 管理工具/RPC |
| P1 | Provider | 多模态 content parts（图片/文件，按能力）、模型目录可配置/刷新、provider-native web/file search、Responses prompt cache 核验、多模型 fallback 链 |
| P1 | Error Recovery | 多模型 fallback 链与持久化冷却、OAuth/凭据刷新恢复、工具幂等键/崩溃安全续跑、模型目录驱动 max output |
| P1 | Background Task | 运行中进程重启 reattach/输出重放、流式输出事件、后台 PTY、批量等待、Artifact/日志文件、前台转后台 |
| P1 | Task System / Team / Worktree | task_delete/过滤/事件/RPC；team worker 重启恢复/RPC/预算聚合/ReviewGate；worktree enter/exit/merge/PR/清理/subagent isolation |
| P1 | ToolUse | read_file 行范围与行号、grep output_mode/type/multiline/head_limit、edit_file 多编辑/补丁/原子写、动态工具暴露/ToolSearch、`ask_user_question` |
| P1 | System Prompt | 按模式/Agent/会话模板与 identity 选择、动态工具/技能指引、模板校验与预览 API |
| P1/P2 | MCP | OAuth/企业认证、sampling/elicitation、Tasks 扩展、资源订阅、stdio 退避重启/进程组清理、ACP/Sidecar |

## 5. 实施顺序与门禁

1. 用户确认本方案与 P0 顺序；
2. 每个 WP 先产出 `docs/research/YYYYMMDD-wpN-*.md`（含 `references/` 全量核对、外部框架、网络检索、候选组件矩阵、选项确认）与 ADR/设计更新；
3. 按 WP-1 → WP-2 → WP-3 → WP-4 → WP-5 实施，每个 WP 完成后提交验收摘要（含测试与门禁），用户验收后 commit/push 再进入下一 WP；
4. 每个 WP 必须保持配置/工具/协议不变量同步更新文档；0.x 开发期 `PROTOCOL_VERSION` 固定 `0.1.0`；新增依赖须符合调研与许可证规则。

## 6. 当前未提交事项说明

`H6 性能/并发基准与 SLO`（criterion 微基准、并发/背压测试、Eval SLO 阈值）已完成并通过门禁，但尚未获得验收提交；本审计未修改任何生产代码。后续实施 P0 前需决定：先验收提交该 H6 改动，或回退/暂存后再开始 P0。

## 7. 实施记录（2026-12-29）

- **WP-1 已完成**：新增 `harness::driver::LoopRuntime` 与 `LoopRuntimeDeps`；`Harness`/`StateMachineAgentLoop::from_harness`/`AgentBuildContext`/Background/Cron/Team/Subagent 注入 turn 共享同一运行时；`DriverRuntime` 重复默认装配已删除；`FileSkillCatalog` 由组合根注入。
- **WP-2 已完成**：`Session.mode`/`agent_profile` 协议与 baseline 列、`ModeRegistry`（code/work/design/team）、`AgentRegistry` 画像、`ConfigScopeResolver`（project→mode→profile→session）、工具过滤/越权拒绝、`mode.list`/`agent.list` RPC、`session.create` 校验、`session.compact` 作用域化。
- **WP-3 已完成**：`ProjectInstructionsLoader`（override 优先级、预算截断、路径标注、元数据缓存失效）、`EnvironmentContextProvider`（平台/shell/日期/Git 分支与限时脏状态）、`TodoFragment`、上下文预算、Compaction 提示词 v2 与 cassette 重录；每模型步重建保证压缩后恢复。
- **WP-4 部分完成**：新增 `turn.submit`、`event.subscribe`、`event.desync`、IPC 读写分离与有界 outbound 队列、`LocalClient` 多路复用与通知广播；单连接 submit→event→approval→completed 与 submit→cancel 测试通过。`turn.start` 保留同步便捷路径；模型/工具 token 级 delta 事件列入 P1。
- **WP-5 部分完成**：`session_todos` 表 + `SessionTodoRepository` + `todo.updated` 事件 + `todo.list` RPC + `todo_write` 状态化与上下文注入；Skill frontmatter 扩展字段映射与披露；`permission.mode`/`permission.rules`（配置总数 136）与动态 `PermissionPolicyEvaluator`；子代理审批通过 `SessionApprovalProxy` 冒泡父会话。命令 Hook 配置、审批记忆/规则写入、Skill 工具强制约束列入 P1。

## 8. P1 实施记录（2026-12-29）

- **已落地**：`read_file` 行范围/行号；`grep` output_mode/multiline/type/head_limit；`edit_file` 多编辑 + 原子写；压缩结构化摘要、工具结果清理、`harness.compaction_model`、Pre/PostCompact Hook；`prompt.list`/`prompt.preview` 与 `memory.list`/`memory.delete` RPC；子代理 `fork_context` 与 Profile `model`/`max_model_calls`；错误恢复多模型 fallback 链；`task_delete` 与 `task_list.status`（工具 + `task.list`/`task.delete` RPC）；后台 `wait_terminal` + `background_wait`（配置 137、工具 49）。
- **仍未落地**：Provider 多模态/动态模型目录/provider-native search；Memory 语义/向量检索与自动提炼；Team worker 重启恢复/ReviewGate；Worktree merge/PR 与子代理 worktree 隔离；MCP OAuth/sampling/elicitation/Tasks/ACP；命令 Hook 配置化与审批永久规则。详见 `docs/research/20261229-harness-p1-upgrade.md`。

## 9. P2 实施记录（2026-12-29）

- **已落地（ADR-0025，配置种子 151、内置工具 52、`PROTOCOL_VERSION=0.1.0`）**：
  - **事件流**：`event.delta` 瞬时通知（`TransientEvent` 文本/reasoning/工具参数增量），`TransientEventBus` 仅广播不落库；IPC `event.subscribe` 同时消费 DB 游标与瞬时总线，慢消费者失步提示重同步；模型步改为直接消费 `ProviderStream`。
  - **Provider**：`ChatMessage` 升级多模态 `ChatContentPart`（文本/图片/文件），OpenAI Chat/Responses/Anthropic 协议映射与附件持久化（`messages.attachments_json`）；配置化原生 Web Search（`provider.native_web_search`）、Responses `prompt_cache_retention`；`provider.model_catalog` 配置覆盖 + `model.list` 可选远端 `/models` 刷新。
  - **记忆**：`EmbeddingProvider` + OpenAI 兼容 `/embeddings` 适配器、`HybridMemoryRetriever`（词面 ∪ 语义候选、语义千分比信号）、`DefaultMemoryRanker` 多信号权重；Turn 后 `ProviderMemoryExtractor` 自动提炼（脱敏、去重、预算/账单记录，默认关闭）；7 条 `memory.semantic/embeddings` + 2 条 `memory.auto_extract` 配置。
  - **Hooks/审批/Skill**：异步 `HookRegistry::evaluate_async`；配置化命令 Hook（argv、stdin JSON、stdout 决策、退出码 2 阻断、超时、cwd/env 白名单、输出上限、脱敏、失败策略、显式 opt-in）；新增 SessionStart/SessionEnd/SubagentStart/SubagentStop 事件（SessionStart/Subagent 生命周期已接线）；`ApprovalDecision::{AllowSession,AllowAlways}` + `ConfigPermissionRuleWriter` 写入会话/用户规则 + `permission.approval_ttl_ms` + `approval.list`/`permission.explain` RPC；Skill `allowed-tools` 真实收窄模型工具集与调用校验，`references/scripts` 资源列举、`skill.list`/`skill.load` RPC、内置示例技能与 provenance。
  - **Worktree/Cron/后台/MCP**：Worktree `merge_worktree`/`create_worktree_pr`/`cleanup_worktrees` + Git/GitHub CLI 端口；Cron `cron.list`/`cron.delete`/`cron.run_now` RPC；后台 `background.list`/`output`/`kill` RPC；MCP 启用 `rmcp auth + elicitation`，支持 OAuth 客户端凭据（`OAuthState` + `AuthClient`）、Sampling（`ProviderMcpServerRequestHandler`，无工具/无本地上下文并限流限长）、Elicitation 端口（默认 Decline）、SEP-2663 Tasks（`call_tool_once` + `tasks/get` 轮询 + 取消/超时）与任务能力声明。
- **已知边界（后续批次）**：
  - Team worker 运行态仍为进程内状态，重启恢复/ReviewGate/预算聚合待补；Worktree enter/exit 与子代理 worktree 隔离待补。
  - Background PTY、跨重启 reattach/输出重放、前台转后台与日志 artifact 待补（当前重启标记 `interrupted` 并保留终态输出）。
  - Cron pause/resume/update/事件触发/多进程租约待补。
  - MCP 交互式浏览器 OAuth 登录、Elicitation UI 回调、stdio 退避重启与 ACP/Sidecar 待补。
  - `memory.search`/`memory.update` 独立 RPC、ContextCompact 独立微压缩阶段与压缩评测集扩充待补。
