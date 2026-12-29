# 核心 Harness 组件与装配联动缺口审计

- 日期：2026-12-29
- 范围：`crates/oc-core/src/harness/*`、`crates/oc-core/src/rpc/*`、`crates/oc-core/src/ipc.rs`、`crates/oc-protocol`、`crates/oc-agent`、`plugins/` 及 `docs/design/harness/00..15` 已审核设计
- 状态：审计完成，待用户确认修复优先级（本轮未修改生产代码）
- 关联方案：`docs/design/harness/16-核心Harness缺口审计与补齐方案.md`

## 1. 审计结论（摘要）

当前 Harness 并不是“缺少模块”，而是三个层面同时不达标：

1. **能力深度不足**：项目指令（AGENTS.md/CLAUDE.md）、环境上下文、可配置权限/Hooks、持久化 Todo、Skill 标准字段/缓存、多模态 Provider、事件流/流式 Turn、Subagent 续聊/fork/审批冒泡、Memory 语义检索与自动提炼、Compaction 结构化摘要/压缩后重建等关键能力缺失或只有最小实现。
2. **运行时装配不统一**：存在 `StateMachineAgentLoop::new` 与 `from_harness` 两条分叉装配路径，且后台/Cron/Team/Subagent 注入 turn 各自手写 `AgentLoopDeps` 再调用 `new`；`new` 内部自建默认 Context/Compaction/Telemetry 并硬编码 `FileSkillCatalog::user_default()`，自定义端口无法注入；`Harness.agents`/`AgentRegistry` 在生产链路未被使用。
3. **模式/Agent/配置作用域未进入运行时**：`ModeCapabilityPack` 只在协议与示例插件中存在，核心未消费；`Session` 没有 `mode`/`agent_profile` 字段；`EffectiveScope` 只在配置 CLI 与健康检查使用，`RuntimeConfig` 启动时按默认作用域解析一次；每个会话/项目/模式/Agent Profile 无法真正覆盖提示词、工具集、策略、模型、预算。

因此本轮建议**停止继续扩展外围 H6 项**，按 P0→P1 顺序补齐核心运行时与装配层（见设计 16）。

## 2. 跨组件与装配联动缺口（P0）

| 编号 | 缺口 | 代码证据 | 影响 | 参考 Agent 事实 |
|---|---|---|---|---|
| X-1 | 两套 Loop 装配路径 + 注入 turn 重复装配 | `driver/assembly.rs:34-51`（`AgentLoopDeps` 仅 7 字段）；`driver/assembly.rs:67`（`DriverRuntime::build` 自建默认端口）；`driver/assembly.rs:157,191`（硬编码 `FileSkillCatalog::user_default()`）；`background/notification.rs:118`、`cron/scheduler/execution.rs:60`、`team/delivery.rs:35`、`subagent/notification.rs:79` 各自 `StateMachineAgentLoop::new(AgentLoopDeps{...})` | 自定义 Context/Compaction/Telemetry/SkillCatalog/Memory 端口对注入 turn 失效；配置与行为在普通 turn 与注入 turn 间可能漂移；违反设计 00“唯一组合根、100% 可替换” | Rig 以 `AgentBuilder`/`AgentRun` + 注入依赖构造；OpenCode 以 Effect Layer 统一注入服务；AgentScope 以 `Model`/`Memory`/`Toolkit` 注入 Agent |
| X-2 | `AgentRegistry` 未进入运行时 | `assembly/harness.rs:83,156` 创建 `AgentRegistry::builtin()`，但除测试与 `subagent/child.rs::build_loop`/`team/worker.rs::build_teammate_loop` 直接 `ReActAgent::new` 外无调用点 | Agent 体系（`Agent`/`ReActAgent`/策略/白名单）只是旁路实现，不能按 session/agent profile 选择；模式与 Agent 定义无法统一扩展 | Codex `multi_agents_spec.rs`/agent types；OpenCode `agent` 配置 + mode；AgentScope `Agent` 配置化 |
| X-3 | 模式（code/work/design/team）不是运行时一等概念 | `oc-protocol/src/types/agent.rs:31` 定义 `ModeCapabilityPack`，仅 `plugins/oc-plugin-code/src/lib.rs:48` 注册；`crates/oc-core/src` 无任何引用；`Session`（`oc-protocol/src/types/session.rs:28`）无 `mode`/`agent_profile` | 多模式只是 7 个静态提示词模板 + 全局 `HarnessSettings`；无法按模式切换工具集/策略/模型/预算/提示词 | Codex profile/approval/sandbox 配置按线程；OpenCode mode/agent + permission rules；Claude Code 模式/技能/子代理提示词 |
| X-4 | 配置作用域未在 Turn 生效 | `crates/oc-cli/src/main.rs:160` 与 `runtime_config/reload/service.rs:76` 使用 `EffectiveScope::default()`；`rpc/handlers/system.rs:65` 仅健康检查按默认作用域；`Session` 无作用域字段；turn 启动不解析项目/模式/Agent/Session 覆盖 | `config_definitions/config_values/config_history` 的分层能力形同虚设；多会话/多项目无法使用不同配置 | OpenCode `Permission.Policy.fromRules(agent.permissions, owner.permissions)` 按 agent/session 合并；Codex 线程级 approval/sandbox/model 配置 |
| X-5 | 上下文工程过薄 | `context/assembler.rs:24` 仅 5 个片段（system/skills/compaction/memory/conversation）；全仓无 `AGENTS.md`/`CLAUDE.md` 读取代码；`prompts/templates/code.md:1` 只注入 workspace/platform；无 git 状态/目录结构/todo/plan/文件状态片段 | 系统提示词写着“遵守 AGENTS.md”但实际不注入；模型缺少仓库约定、环境事实、当前计划与压缩后恢复信息；上下文质量远低于 Claude Code/Codex/OpenCode | Codex `core/src/agents_md.rs`（根→cwd 向上/向下收集、user/project 合并、`project_doc_max_bytes` 预算）；OpenCode `session/instructions.ts`（向上发现、512KiB 上限、按目录去重、压缩时不重复注入）；Pi 识别 `AGENTS.md/CLAUDE.md/AGENTS.override.md` |
| X-6 | Turn 同步阻塞 + 无事件订阅/流式协议 | `rpc/handlers/turn.rs:21-56` 在 `turn.start` 内 `await run_turn` 直到结束；`ipc.rs:68-96` 单连接顺序处理；`oc-protocol/src/lib.rs` methods 无 `event.subscribe`（仅 `event.list` 轮询）；`EventKind` 无文本/推理/工具参数增量事件；测试用两个连接模拟审批（`tests/harness_rpc.rs:47`、`tests/mcp_client_stdio.rs:375`） | TUI/桌面端无法实时展示流式输出/工具进度；单连接无法在 turn 运行中 `turn.cancel` 或 `approval.respond`（会死锁直到超时）；设计 8/标准协议文档中的 `event.subscribe` 慢消费者语义未实现 | OpenCode `packages/core/src/bus.ts`（typed PubSub/Stream subscribe、慢订阅隔离）；Codex app-server `turn/*` 事件流 + `approval_policy`/`sandbox_mode`；Pi `agent-loop.ts` 事件流 |
| X-7 | Policy/Permission/Hooks 不可配置 | `assembly/builders.rs:24` 固定 `default_code_rules()`，无 DB 规则/作用域/模式；`hooks/registry.rs:18-25` 内置仅 `AuditHook`，无配置化命令 Hook/settings/DB 种子；`ApprovalDecision` 仅 Allow/Deny（无“本会话允许/始终允许”）；`approval` 无 `approval.*` 配置项；Hook 仅 4 事件 | 用户无法按项目/模式自定义 allow/ask/deny 与审批模式；无法接入 Claude Code/Codex 风格命令 Hook；审批不可记忆规则；子代理审批未冒泡到父会话事件流（`subagent/child.rs:145` 直接用父 ApprovalGateway，但 `ApprovalBroker` 按 `session_id` 精确匹配，父 UI 监听父会话事件） | Codex `AskForApproval`/`SandboxMode` 线程级策略；OpenCode permission rules（agent/owner 合并、save rules）；Codex `hooks` crate / OpenCode hooks；Claude Code hooks 配置（matcher/command/blocking） |

## 3. 分组件缺口矩阵

| 组件 | 现状（证据） | 主要缺口 | 优先级 | 补齐方向 |
|---|---|---|---|---|
| AgentLoop | `StateMachineAgentLoop` 状态机/快照/预算/恢复已有；`driver/turn_lifecycle.rs:37` 同步 `run_turn` | 无 steering/follow-up 队列中途注入（设计 03 后续项）；仅 `LoopStrategy::ReAct`（`oc-agent/src/strategy.rs`）；装配分叉（X-1）；无 per-session loop 配置解析（X-3/X-4） | P0 | 统一 loop deps/factory；turn 级作用域设置解析；后续增加 `steer/follow_up` 队列与策略扩展点 |
| ToolUse | 12 类基础工具 + 47 内置工具（`tools/registry.rs`）；ToolExecutor 管线/并行调度/Spill 已有 | `context_step.rs:176` 每步注入全部 `tools.definitions()`（无模式/Agent 裁剪、无工具搜索/延迟加载，47 工具 schema 占大量 token）；`read_file` 仅 path（无行范围/行号）；`grep` 缺 output_mode/type/multiline/head_limit；`edit_file` 仅单次精确替换；缺 `ask_user_question` 等交互工具 | P0/P1 | 按 Mode/Agent 白名单动态工具集 + ToolSearch；补齐 read/grep/edit 选项与补丁式编辑；交互工具 |
| Skill | `skills/catalog.rs` 仅读 name/description/body；`agent-skills 0.4` 支持 `allowed_tools`/`metadata` 但未映射；每模型步 `spawn_blocking` 重扫磁盘 | 不执行 `allowed-tools`、无 metadata（model/版本/许可等）、无内置示例技能、无目录缓存/热刷新、无附加资源（references/scripts）列举、无 RPC/命令列出与加载、`FileSkillCatalog::user_default()` 硬编码 | P0 | 完整映射 `agent-skills` Frontmatter（allowed-tools/metadata）；工具白名单与模型/模式约束；目录缓存 + 失效；内置示例技能；RPC `skill.list/load`；注入端口化 |
| Context | `DefaultContextAssembler` 5 片段（`context/assembler.rs:24`）；`prompts/templates/code.md` 仅 workspace/platform | 无 AGENTS.md/CLAUDE.md、环境/git、todo/plan、文件状态、附件/多模态；压缩后不重建项目指令与计划状态；无“关键信息保留”策略 | P0 | 新增项目指令/环境/todo/计划片段；预算与优先级；压缩后重注入；与 P0-4 流式上下文观测 |
| Permission | `PolicyRule/PolicyPipeline/Guardrails` 已有；但规则固定 `default_code_rules()`；`ApprovalBroker` 内存态；`ApprovalDecision::{Allow,Deny}` | 无 DB/配置化规则与按项目/模式/Agent 覆盖；无权限模式（default/acceptEdits/plan/bypass）；无“允许本会话/始终允许”规则记忆；审批 TTL 仅 per-obligation 可选、无全局配置；无审批查询 RPC；子代理审批不可见父会话 | P0 | 规则表/配置中心持久化与作用域解析；权限模式；审批记忆（写回规则）；审批事件冒泡（子代理/团队统一）；审批 TTL 配置 |
| Hooks | `Hook` trait 进程内；`HookRegistry::builtin` 仅 AuditHook；4 事件（UserPromptSubmit/PreToolUse/PostToolUse/Stop） | 无用户可配置命令 Hook（matcher/command/timeout/cwd/env），无 DB/settings 管理；缺 PreCompact/PostCompact、SessionStart/SessionEnd、SubagentStart/SubagentStop 等；无 Hook 输出预算/脱敏/失败语义定义 | P0 | 配置化命令 Hook 适配器 + 安全边界（超时、输出上限、脱敏、显式 opt-in）；扩展事件；Hook 管理 RPC |
| TodoWrite | `tools/todo/mod.rs` 仅格式化并回显 items（无状态） | 不持久化、不发事件、不进入上下文、压缩后丢失、无读回/清空/校验（如唯一 in_progress）、无 UI 投影 | P0 | 会话级 Todo 仓储/状态机 + 事件 `todo.updated` + 上下文片段（每步/压缩后）+ RPC 读取；与任务板明确分工 |
| Subagent | `subagent/` 3 内置 Profile；`child.rs` 复用 `ReActAgent`；后台完成通知/唤醒已有；`state.rs` 内存 `BTreeMap` | 无 fork 上下文/续聊/消息；无 worktree 隔离；审批未冒泡父会话；Profile 不能从 Agent/Skill/配置扩展（仅内置 3 个）；后台运行态重启不恢复；模型/预算不可按子代理配置 | P1 | fork/resume/send_message；worktree 隔离；审批冒泡（复用 TeamApprovalGateway 思路）；Profile 配置化；后台持久化恢复 |
| System Prompt | 7 个静态模板（`prompts/builtin.rs`）；全局 `harness.prompt_template`/`identity_prompt` | 无模式/会话级选择；不注入项目指令/环境/工具/技能动态说明；identity 仅全局；无模板变量校验/预览 API；`codex`/`claude-code` 模板与实际工具集不完全对应（无动态工具指引） | P0 | 按 Mode/Agent Profile 选择模板与 identity；注入项目/环境片段；支持会话级模板覆盖；模板渲染校验与预览 RPC |
| ContextCompact | `compaction/` 阈值/溢出/手动、切点保护工具对、摘要落账已有 | 无微压缩/tool-result 清理；摘要为自由文本（未强制文件/决策/命令/未决问题结构）；无压缩后重注入（AGENTS.md/todo/plan/最近文件）；无 Pre/PostCompact Hook；摘要模型不可单独配置；无压缩信息保留评测集 | P1 | 结构化摘要模板与 schema；微压缩；压缩后恢复片段；摘要模型/预算配置；Hook 接入；压缩评测场景 |
| Memory | `memory/` SQLite 存储、词面召回（`query_terms` 取最后用户消息）、排序/衰减、脱敏、6 配置、remember/forget | 无向量/语义检索适配；无自动提炼（turn 结束后台提取）；无去重/冲突更新；召回仅依赖最后一条用户消息词面；无 `memory.list/search/update` RPC/工具；无记忆管理 UI | P1 | 语义检索端口 + sqlite-vec/embedding 适配评估；turn 后自动提取与去重（脱敏）；工具/RPC 管理；召回多信号（任务/文件/技能） |
| Error Recovery | `recovery/` 已有截断升级/续写、溢出压缩、过载 fallback、流中断重试、空响应纠正、工具失败环 | 无多模型 fallback 链与持久化冷却；无凭据/OAuth 刷新恢复；无工具幂等键/崩溃后续跑；模型 max output 不取目录能力；恢复状态仅 turn 内 | P1 | fallback 链与冷却持久化；凭据刷新恢复；工具幂等/恢复协调；模型目录驱动输出上限 |
| Background Task | `background/` 端口 + SQLite 持久化 + interrupted 恢复 + 完成回灌/唤醒 + 4 工具 | 运行中进程重启不重附着/不续流；无 live 输出事件推送；无后台 PTY 交互；无多任务批量等待；无输出落文件/Artifact；无前台命令自动转后台 | P1 | 进程 reattach/输出重放；事件流式输出；后台 PTY；批量等待；Artifact/日志文件；前台超时转后台 |
| Task System | `tasks/` 5 工具 + SQLite CAS/依赖/owner/worktree 绑定 + 认领 | 无 task_delete/归档；无优先级/标签/搜索；无任务事件/客户端推送；无跨会话/团队 RPC 管理；无任务与 Todo/Plan 关联视图 | P1 | 删除/归档与过滤；任务事件与 RPC；优先级/标签；与 Todo/Team 视图联动 |
| Agent Team | `team/` SQLite 持久团队/成员/邮箱、优先级/协议握手、审批冒泡、任务板、多轮 worker | worker 运行态仅内存（重启不恢复/不续跑）；无 team RPC/UI 管理端点；无跨 Agent 预算聚合；无 ReviewGate；无跨进程消息总线/租约 | P1 | worker 重启恢复（持久队列 + idle 重启）；RPC 管理；预算聚合；ReviewGate；跨进程总线 ADR |
| Worktree | `worktree/` git CLI create/remove/keep + 注册表 + task 绑定 + teammate `cwd_override` | 主 Agent 无 enter/exit worktree 工具（仅会话创建时 `worktree` 字段）；无 merge/PR/自动清理 sweep；子代理无 isolation；worktree 删除/冲突细节与 `git` 错误映射有限 | P1 | `enter_worktree`/`exit_worktree`；merge/PR 与清理；subagent isolation；更完整 git 状态与并发保护 |
| MCP | 官方 `rmcp 3.17.0` 双代协议、stdio/HTTP、MRTR、目录 refresh/subscription、资源/提示词 5 工具、自动同步 | 无 OAuth/企业认证；无 sampling/elicitation；无 Tasks 扩展；无单资源 `resources/subscribe`；二进制资源仅元数据；stdio 异常退出无退避重启/进程组清理；无 ACP/Sidecar | P1/P2 | OAuth/凭据；sampling/elicitation；Tasks；资源订阅；stdio 监督重启；ACP 适配器 |
| Provider | 三协议（OpenAI Chat/Responses、Anthropic）、统一事件流、重试/限流/熔断/成本/账本、结构化输出、reasoning、prompt cache、精确 token 计数 | `ChatMessage` 仅文本（`provider/types.rs:177`）但能力声明 `supports_vision=true`；模型目录静态 6 个（`provider/catalog.rs`）；无 provider-native web/file search；无动态模型列表；无多模态/文件附件；无 Responses prompt cache 细节核验；无多模型 fallback 链 | P0/P1 | 多模态 content parts（文本+图片/文件，按能力门控）；模型目录可配置/刷新；native search 适配；fallback 链与模型能力驱动参数 |

## 4. 参考 Agent 对照证据（摘要）

| 参考项目 | 直接证据 | 对本项目的启示 |
|---|---|---|
| Codex | `codex-rs/core/src/agents_md.rs`（root→cwd 收集、user/project 合并、`project_doc_max_bytes` 预算、fallback 文件名）；`app-server-protocol/src/protocol/{v1,v2}/*` 线程级 `approval_policy`/`sandbox_mode`；`hooks/src/*`；`codex-rs/core/src/agents_md_tests.rs` | 项目指令必须成为运行时上下文片段并受预算控制；权限/沙箱/审批策略是会话级配置而非全局常量 |
| OpenCode | `packages/core/src/session/instructions.ts`（向上发现、512KiB 上限、按目录去重、压缩提示词明确不重复注入指令文件）；`packages/core/src/bus.ts`（PubSub/Stream 事件订阅、typed subscribers、慢订阅隔离）；`packages/core/src/tool/plugin/todo.ts`（tool metadata/事件）；`packages/core/src/automation/shell.ts`（`Permission.Policy.fromRules(agent.permissions, owner.permissions)` 按 agent/owner 合并） | 事件订阅与流式输出是客户端能力基础；指令文件要合并/去重/限额；Todo 应有状态与事件；权限规则按作用域合并 |
| Rig | `Cargo.toml`、`test-support/rig-harness-test-support`、`AgentRun`/ticket 模式 | Loop 依赖注入与状态机边界；测试支撑独立成包 |
| DeepSeek Harness | `packages/core/tools/src/batch.ts`（工具批并行/跳过语义）、`benchmarks/AGENTS.md`、`packages/core/tools/src/contracts.ts`（tool effect kind：planning/question/web 等） | 工具效果分类影响并发与权限；基准/预算为审阅常量 |
| Pi | `packages/coding-agent/src/core/tools/renderers/read.ts`（`AGENTS.override.md/AGENTS.md/CLAUDE.md` 资源文件识别）；`apps/roam/test/things/fake-clock.ts` | 指令文件命名优先级；确定性测试支撑 |
| Claude Code / AgentScope / PydanticAI / LangGraph | 本地 `references/system-prompts-leaks`、`claude-code` 文档；`AgentScope tests/utils.py::MockModel`；PydanticAI/LangGraph 官方测试文档（见 `docs/research/20261229-testkit-fault-injection.md`） | 系统提示词/技能/子代理/工具/权限应形成统一运行模型；外部框架以 fake model/评估层为主，无 Rust 运行时可直接复用 |

## 5. 结论与推荐

- 核心问题不是单点 bug，而是**运行时装配、作用域配置、上下文工程与事件流**四项基础设施未闭环，导致 18 个组件大多停留在“可运行最小实现”。
- 推荐按 `docs/design/harness/16-核心Harness缺口审计与补齐方案.md` 的 P0 五个工作包依次补齐：
  1. **WP-1 统一运行时组合根与全端口注入**（含 AgentRegistry 接入、注入 turn 复用同一工厂、移除硬编码 skills/自建默认运行时）；
  2. **WP-2 会话模式/Agent Profile/作用域配置生效**（Session.mode/agent_profile、ModeCapabilityPack 装配、`EffectiveScope` 解析到 turn 快照、工具/提示词/策略/模型按模式生效）；
  3. **WP-3 项目指令、环境与 Todo/Plan 上下文工程 + 压缩后重建**；
  4. **WP-4 事件流、异步 Turn、订阅与单连接审批/取消闭环**（`event.subscribe`、流式 delta 事件、慢消费者水位、`turn.start` 异步化）；
  5. **WP-5 配置化 Permission/Hooks、持久化 Todo、Skill 标准完整化**。
- P1 补齐：Subagent fork/续聊/审批冒泡/worktree、Provider 多模态/动态目录/fallback、Memory 语义与自动提炼、Compaction 结构化/微压缩、Background 重启续流与 PTY、Task/Team/Worktree/MCP 的恢复与管理端点、Error Recovery 持久化 fallback 链等。
- 每个 WP 实施前按 AGENTS.md 第 9/10 节产出对应 `docs/research/YYYYMMDD-*.md`、ADR 与设计文档更新，并经用户确认方案后编码。
