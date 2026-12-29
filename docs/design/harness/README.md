# OpenCreative Harness 技术方案包

> 状态：**已审核（2026-12-28）· H1–H5 核心运行时、H2 Provider 能力与全量模块目录化已完成，H6/H7 与扩展协议推进中**
> 日期：2026-12-24  
> 审核记录见 [REVIEW.md](./REVIEW.md)；按路线图 H1 开始实施，其他阶段逐阶段验收

## 说明

本目录是对 Harness 工程所有组件、流程与算法的目标技术方案，不代表当前代码已经达到目标。当前 `oc-core` 中的实现视为“可运行参考实现”，审核前不继续扩展或重构。

## 实施快照（2026-12-28）

- **持久化**：全面迁移 SeaORM 2 + DDD（`domain::repositories` → `infrastructure::persistence::{entities,mappers,repositories,migrations}`），见 ADR-0003；配置/历史/Outbox、压缩/事件、会话/事件均事务原子写入；新增运行快照、Spill、审批持久化；`Store` 兼容门面与旧 `settings`/`provider_configs` 表已删除，组合根直接依赖 `Repositories`。
- **Provider**：统一 `ProviderEvent` 流；`openai_chat`、`openai_responses`、`anthropic_messages` 三适配器；`HttpTransport`（`reqwest`）+ SSE 解码（复用 `sse-stream`）；`ProviderRegistry/Factory`、`ModelCatalog`、`RetryPolicy`/`RetryingProvider`；`harness/provider/resilience/` 提供 `RateLimiter`（`governor` GCRA keyed 限流）、`CircuitBreaker`（`atomic-circuit-breaker` 连续失败与半开探测）、`CostCalculator`/`CostLedger`（持久化 `model_calls` 账本）/`CostRecorder` 与 `tokens.cost_micros` 指标；Retry-After 使用 Codex/Rig 已验证的 `httpdate` 并支持 `x-ms-retry-after-ms`/HTTP-date；三协议结构化输出与 reasoning 透传（含签名、redacted/encrypted 内容）、Provider 级 Cassette 录制/回放、真实厂商 `#[ignore]` 契约测试已落地；CLI 已按限流 → 熔断 → 重试装配，13 条弹性配置经单一 baseline 配置中心解析；研究记录见 `docs/research/20261225-provider-resilience-cost.md`、`docs/research/20261225-provider-structured-reasoning-cassette.md`。
- **工具与执行环境**：`ToolRegistry` 端口 + 12 个内置工具（`glob`/`grep` 通过 `SearchBackend` 端口复用 ripgrep 引擎 `ignore` + `grep-searcher` + `grep-regex`，支持正则/字面、上下文、忽略规则与隐藏文件开关；`edit_file` 多处命中歧义保护）；`ToolExecutor` 管线（JSON Schema（`jsonschema`）→ 策略/护栏 → 审批 → 执行环境 → 结果治理）；所有工具经 `ExecutionEnvironmentResolver` 解析，`sandboxed` 不可用时 fail closed；工具输出溢出写入 Spill；研究记录见 `docs/research/20261225-ripgrep-search-tools.md`。
- **Web 工具（2026-12-25）**：`harness/web/` 提供安全抓取（`reqwest` + `htmd` + 自定义 DNS 解析器，SSRF/DNS rebinding 防护、禁用环境代理、逐跳重定向校验与预算）与可插拔搜索体系：`WebSearchProvider` 接口内置 DuckDuckGo、Brave、Tavily、Exa、Firecrawl、Perplexity，`CompositeWebSearchBackend` 支持指定具体引擎或显式 `provider=auto`（`ordered`/`round_robin`/`random` + 可配置 `auto.order`；默认 DuckDuckGo 具体引擎，auto 不会隐式开启）；各带密钥 provider 通过独立 `api_key` 凭据引用启用；`web_fetch`/`web_search` 已接入统一 `ToolExecutor`，输出标注不可信外部内容；16 项有效配置由单一 baseline 种子进入配置中心；研究记录见 `docs/research/20261225-web-tools.md`、`docs/research/20261225-web-search-providers.md`。
- **PTY 与可配置终端（2026-12-25）**：`ExecutionEnvironment` 支持 `Pipe/Pty`，复用 `portable-pty 0.9.0`；命名 OS 线程隔离阻塞 IO、非阻塞输入/应答、`vt100 0.18.1` 回调应答终端查询、PTY 创建串行、环境净化与 Windows 异步关闭；`harness/terminal/` 提供 `ShellResolver`/`SystemShellResolver`，支持 Windows `default|bash|cmd|powershell7|powershell`、Unix `$SHELL` 默认与显式路径覆盖；`run_command` 支持 `command`（配置 shell）与 `program`（直接 argv）互斥输入；配置项经单一 baseline 进入配置中心；研究记录见 `docs/research/20261225-pty-execution.md`。
- **策略/审批/凭据**：声明式规则（工具/路径前缀/命令前缀/作用域/优先级/义务）、`PolicyPipeline` + 路径/危险命令护栏；审批绑定 call_index/参数摘要/controller epoch/过期时间；`CredentialProvider`（env/file/composite）与脱敏（密钥包装复用 `secrecy`）。
- **上下文/压缩**：`TiktokenTokenEstimator`（复用 `tiktoken-rs` `o200k_base` + `lru` 缓存）、`ContextFragmentProvider`、`ContextAssembler`、`CutPointSelector`（保护工具调用/结果对）、`SummaryGenerator`、`CompactionEngine`、`CompactionTrigger`（阈值/溢出/禁用策略）；Provider `ContextOverflow` 后执行单次压缩恢复并重新投影上下文，摘要调用计入账单与预算、受墙钟约束，触发原因写入压缩快照与事件；多次压缩从上次保留边界开始，Driver 与 `session.compact` 共用同一引擎；研究记录见 `docs/research/20261228-context-overflow-recovery.md`。
- **Prompt Cache（2026-12-28）**：`PromptCacheStrategy` 使用模型/系统提示/工具声明稳定指纹；OpenAI 映射 `prompt_cache_key`，Anthropic 映射 `cache_control`；`TokenUsage` cache read/write 持久化到 `model_calls`，计入成本、遥测与 `runtime.cost`；配置开关 `harness.prompt_cache_enabled`；研究记录见 `docs/research/20261228-prompt-cache.md`。
- **Context Budget 与精确计数（2026-12-28）**：`ContextBudgetPlanner` 取配置窗口与模型能力窗口的较小值，扣除输出预留；`ChatProvider::count_tokens` 对 OpenAI 复用已有 `tiktoken-rs`，对 Anthropic 调用官方 `count_tokens` API，失败回退 estimator；开关 `harness.exact_token_counting`；研究记录见 `docs/research/20261228-token-counting-budget.md`。
- **运行时**：`AgentLoop`/`StateMachineAgentLoop`、`TurnCoordinator`、`RunSnapshot`（版本 2，含预算用量）全流程保存与启动恢复；`BudgetManager` 硬限制覆盖工具/token/输出 token/估算成本/墙钟，超限返回稳定失败码；`TelemetrySink`（内存实现）已埋入 turn/model/tool；数据库配置中心已驱动 CLI 启动参数与 Provider/模型配置，`config.*` 与 `runtime.cost` RPC 已提供；研究记录见 `docs/research/20261225-persistent-billing-budget.md`。
- **MCP 扩展**：基于官方 `rmcp` 3.17.0 实现 `McpSession`/`McpSessionFactory` 与 `DefaultMcpClientManager`；同时支持 Legacy（≤ 2025-11-25）与 Stateless（2026-07-28）双代协议、stdio 子进程与 Streamable HTTP、凭据注入、MRTR 多轮输入、工具分页缓存与错误映射；`McpToolAdapter` 将 MCP 工具以 `mcp__<server>__<tool>` 注册进 `ToolRegistry`，自动经过策略/审批/输出治理；`mcp.servers` 配置已接入 `RuntimeConfig` 与 CLI 启动；研究记录见 `docs/research/20261225-mcp-dual-era.md`。
- **依赖复用审计（2026-12-25）**：IPC 行帧统一使用 `tokio-util` `LinesCodec` 并共享 `oc-protocol::MAX_IPC_FRAME_BYTES`；工具 Schema/glob/遍历、SSE、密钥包装已替换为成熟 crate，详见 `docs/research/20261225-harness-dependency-audit.md`。
- **全量模块目录化重构（2026-12-25）**：按 `AGENTS.md` 与 `.claude/rules/` 的单文件/函数规模与单一职责规则，将剩余 Harness 组件 `driver/`、`policy/`、`tool_executor/`、`context/`、`approval/`、`tools/`、`provider/`、`mcp/`、`execution/`、`compaction/`、`search/` 全部拆为目录模块；同时拆分 Core 的 `config_system/`、`runtime_config/`、`rpc/`（handlers 按领域）、`infrastructure/persistence/`（database、entities 按表、mappers/repositories 按聚合、migrations 单一 baseline）、`oc-protocol/src/types/` 与 `oc-agent` 纯状态机。所有生产文件 ≤ 400 行（目标 ≤ 300）、无内联 `#[cfg(test)]`，测试按领域/场景拆分且单文件 ≤ 500 行；同时删除内部兼容别名/门面、旧表与旧配置键，规则与实证清单见 `AGENTS.md` 与 `docs/standards/agent-verified-components.md`；研究记录见 `docs/research/20261225-harness-module-refactor.md`。
- **系统提示词体系（2026-12-28）**：内置 7 套模板（枚举 `BuiltinPrompt`：自写 code/design/work/general + 直接内嵌快照原文的 claude-code/codex/opencode 变体），支持 `{{workspace}}`/`{{platform}}`/`{{identity}}` 变量与配置化身份提示词；已克隆 `references/system-prompts-leaks` 作为只读研究语料；研究记录见 `docs/research/20261228-system-prompts.md`。
- **后台任务（2026-12-28，s13）**：`BackgroundTaskManager` 端口 + `InMemoryBackgroundTaskManager`，经 `ExecutionEnvironment::spawn_streaming` 启动（沙箱策略与 fail-closed 同样作用于后台进程）；有界环形输出（默认 64KiB）+ 字节偏移增量读取（UTF-8 边界安全）+ `wait_output` 有界等待（`watch` 通知，上限可配置）；进程退出后有界排空读取并中止，Unix 进程组 / Windows `taskkill /T` 终止进程树；`background_start`/`background_list`/`background_output`/`background_kill` 归入 `tools/background/`；3 条配置进入 baseline；研究记录见 `docs/research/20261228-background-tasks.md`。
- **子代理（2026-12-28，s06 A+）**：`harness/subagent/`（`SubagentManager` 端口 + `DefaultSubagentManager` + `SubagentRegistry`：general-purpose/explore/plan）复用 `ReActAgent`/`StateMachineAgentLoop`/`ScopedToolRegistry`；子会话持久化（`sessions.parent_session_id`/`delegation_depth`，继承 controller），父子 `SubagentStarted`/`SubagentCompleted` 事件；工具 `subagent`（同步或 `run_in_background=true`）+ `subagent_list`/`subagent_wait`/`subagent_kill`；后台完成后注入 `<subagent-result>` harness 消息并在父会话空闲时经 `run_injected_turn` 自动唤醒；5 条配置进入 baseline；`PROTOCOL_VERSION` 提升至 `2026-12-28.1`；研究记录见 `docs/research/20261228-subagent.md`、ADR-0005。
- **定时任务（2026-12-28，s14）**：`harness/cron/`（`CronScheduler` 端口 + `DefaultCronScheduler` + `CronRuntime`）复用 `croner 5.1.2` + `jiff 1.1.1` 计算 5 字段 POSIX/Vixie cron 与 IANA 时区；SQLite baseline 新增 `cron_schedules`/`cron_runs`，`CronRepository` 以 SeaORM 事务实现创建配额、CAS 认领、完成回写、TTL 过期与 `interrupted` 恢复；到期注入 `<scheduled-task>` harness 消息并复用 `TurnRegistry::try_start` + `StateMachineAgentLoop::run_injected_turn` 执行；支持一次性/周期、30 天默认 TTL、停机最多补跑一次、忙碌 `skipped_busy`、失败不立即重试与同调度不重叠；工具 `cron_create`（Medium→Ask）/`cron_list`/`cron_delete`（Low→Allow）归入 `tools/cron/`；`run_cron_worker` 随 CLI `serve` 生命周期启动/退出；6 条 `cron.*` 配置进入 baseline；研究记录见 `docs/research/20261228-cron-scheduler.md`、ADR-0006。
- **Agent Teams（2026-12-28，s15，已验收）**：`harness/team/`（`TeamManager` 端口 + `DefaultTeamManager` + `TeamRuntime` + `TeamSettings`）与 SQLite `teams`/`team_members`/`team_messages`（SeaORM 实体/Mapper/仓储）；以 lead 会话为团队根、teammate 为独立子会话；持久邮箱先入队后唤醒，`claim_pending_messages` 事务内写入 `delivered_at_ms` 保证只消费一次；teammate 多轮 worker 首轮执行初始任务、完成后 idle、`send_message` 唤醒、每轮结果 `kind=result` 回传 lead；lead 空闲时后台投递 `<teammate-message>` 并运行 `run_injected_turn`，忙碌时经 `TurnRegistry::wait_idle` 等待当前 turn 结束；`check_inbox` 显式消费 pending；teammate 的 `task_*` 经 `BoardScopedTaskRepository` 共享 lead 任务板；新增 `spawn_teammate`（Medium→Ask）/`send_message`/`check_inbox`/`team_list`（Low→Allow）归入 `tools/team/`（内置工具 34 个），teammate 白名单排除团队创建/`subagent*`/`cron_*`；4 条 `team.*` 配置进入 baseline（配置总数 101）；研究记录见 `docs/research/20261228-agent-teams.md`、ADR-0007。
- **Structured Team Protocol（2026-12-28，s16，已验收）**：`team_messages.priority` 分层（`Control > Lead > Peer`，最高优先级层优先领取且层内 FIFO）+ `shutdown_request`/`plan_approval_request` 控制消息；SQLite `team_requests` 表 + `TeamRequestRepository`（唯一 pending、原子 `pending→approved/rejected/expired/cancelled`、过期 fail closed、团队关闭取消 pending）；`TeamManager` 新增阻塞式 `request_shutdown`/`respond_shutdown`（批准后 `Stopped`、拒绝必带原因、超时强制停止）与 `submit_plan`/`resolve_plan`（批准/拒绝带 feedback、超时/取消 fail closed）；新增 `shutdown_teammate`（Medium→Ask）/`shutdown_response`/`submit_plan`/`plan_approval_response`（Low→Allow）归入 `tools/team/`（内置工具 38 个）；`ApprovalGateway::approval_scope` + `TeamApprovalGateway` 将 teammate 审批冒泡至 lead 人类审批通道并记录 `origin_session_id`/`origin_label`（仍校验 lead controller epoch）；3 条 `team.*` 配置进入 baseline（配置总数 104），对外协议 DTO/`PROTOCOL_VERSION` 不变；研究记录见 `docs/research/20261228-team-protocol.md`、ADR-0008。
- **Autonomous Task Claim（2026-12-28，s17，待验收）**：`tasks` 增加 `owner_session_id`/`owner_name`/`revision` 与状态索引，纯规则 `harness/tasks/rules.rs`；`TaskRepository` 新增原子 `claim`（指定任务或 `claim_next` 扫描）与强制 `expected_revision` 的 CAS `update_status`、`release_owned_by`；新增 `task_claim` 工具（默认 Allow，内置工具 39 个），`task_update` 必填 `expected_revision`，`task_list/get` 展示 owner/revision；teammate worker 空闲按“inbox/协议消息 → 自动认领任务板 → `team.idle_poll_ms` 轮询”运行，认领后进入 `StateMachineAgentLoop`，退出释放 in_progress；2 条 `team.*` 配置（配置总数 106），无协议 DTO 变更；研究记录见 `docs/research/20261228-autonomous-task-claim.md`、ADR-0009。
- **Worktree Isolation（2026-12-28，s18，已验收）**：新增 `harness/worktree/`（`WorktreeGit`/`WorktreeManager` 端口 + `GitCliWorktree` + `DefaultWorktreeManager` + `WorktreeSettings`）与 SQLite `worktree_records` 注册表、`tasks.worktree` 绑定列；worktree 固定位于 `<repo_root>/.opencreative/worktrees/<name>`、分支 `oc-wt/<name>`、记录创建时 `base_commit`；新增 3 个 lead-only 工具 `create_worktree`（Medium→Ask，可选绑定 pending 任务且不改状态）/`remove_worktree`（Medium→Ask，in-progress、未提交文件与领先提交默认拒绝，`discard_changes=true` 强制删除并清除 pending 绑定）/`keep_worktree`（Low→Allow），teammate/subagent 白名单排除；`LoopRequest.cwd_override` 贯穿 `StateMachineAgentLoop` 的 `ToolExecutionRequest.cwd` 与系统提示词 `{{workspace}}`（不修改会话持久 cwd），teammate worker 自动认领或 `task_claim` 中途认领 worktree 任务后在 worktree 目录执行（记录/目录缺失 fail closed，不回退主目录）；新增 `worktree.enabled` 配置（默认 true，配置总数 107，内置工具 42），无协议 DTO 变更；研究记录见 `docs/research/20261228-worktree-isolation.md`、ADR-0010。
- **尚待后续阶段**：跨进程消息总线/租约/跨重启 worker 恢复、子代理 fork/续聊/worktree/审批镜像/后台任务持久化、后台任务完成自动回灌/后台 PTY、Cron pause/resume/runNow/update/RPC/UI/事件触发/多进程租约/无人值守审批、更多厂商精确 tokenizer、向量/语义记忆与压缩评测集、microVM 沙箱与出口代理白名单、持久多会话终端/TUI 终端流、ACP/Sidecar、MCP/provider-native 搜索、搜索 provider 同源重试与 cooldown、`UnitOfWork`/Projection、Outbox dispatcher、OTel/EvalRunner。

## 方案清单

| 序号 | 文档 | 覆盖范围 | 状态 |
|---|---|---|---|
| 00 | [现状审计与重构目标](./00-现状审计与重构目标.md) | 当前实现抽象泄漏、差距与风险 | 已审核（2026-12-25） |
| 01 | [总体架构与接口目录](./01-总体架构与接口目录.md) | Ports & Adapters、设计模式、接口全景 | 已审核（2026-12-25） |
| 02 | [主流 Agent 深度对比](./02-主流Agent深度对比.md) | Codex/OpenCode/Pi/rig/Grok Build/DeepSeek Harness 等 | 已审核（2026-12-28 修订） |
| 03 | [Agent Loop 与运行时](./03-AgentLoop与运行时.md) | Driver、状态机、调度、取消、重试、恢复 | 已审核（2026-12-25） |
| 04 | [Provider 与模型系统](./04-Provider与模型系统.md) | 适配器、目录、流式、结构化、限流与降级 | 已审核（2026-12-25） |
| 05 | [工具与执行系统](./05-工具与执行系统.md) | 注册、校验、执行、PTY、沙箱、溢出 | 已审核（2026-12-25） |
| 06 | [上下文、压缩与记忆](./06-上下文压缩与记忆.md) | Context Assembler、Token 预算、压缩、Memory/RAG | 已审核（2026-12-25） |
| 07 | [策略、审批与安全](./07-策略审批与安全.md) | 规则、审批、凭据、护栏、审计 | 已审核（2026-12-25） |
| 08 | [事件、持久化与恢复](./08-事件持久化与恢复.md) | Event Store、投影、租约、快照、幂等与迁移 | 已审核（2026-12-25） |
| 09 | [扩展协议 MCP 与 ACP](./09-扩展协议MCP与ACP.md) | MCP/ACP、Skills、插件、sidecar 生命周期 | 已审核（2026-12-25） |
| 10 | [多 Agent 编排与 Team](./10-多Agent编排与Team.md) | 子代理、调度器、消息总线、预算与验收 | 已审核（2026-12-25，后续阶段） |
| 11 | [可观测性、评测与测试](./11-可观测性评测与测试.md) | OTel GenAI、回放、Eval、Cost/Accuracy、并发与安全测试 | 已审核（2026-12-25） |
| 12 | [重构路线图与验收门槛](./12-重构路线图与验收门槛.md) | 分阶段重构、破坏性演进、退出标准 | 已审核（2026-12-25） |
| 13 | [论文与行业依据](./13-论文与行业依据.md) | 论文、规范、工程实践与引用 | 参考资料 |
| 14 | [配置中心与执行环境](./14-配置中心与执行环境.md) | ExecutionEnvironment 双实现、数据库配置模型与 CLI/GUI 契约 | 已审核（2026-12-25，H1 已落地） |

## 统一方案模板

每个组件方案都必须包含：问题域与目标/非目标、主流实现对比、理论与工程依据、目标架构与依赖方向、trait/port 接口、核心算法与流程、扩展点与配置、并发/取消/恢复、安全与可观测、测试与验收、当前实现差距与迁移影响。

## 审核与变更

- 审核时逐项标记：`通过 / 修改后通过 / 拒绝`，并记录待决问题。
- 审核通过后更新本文件与对应方案状态，形成 ADR/RFC（涉及公共接口或持久化不变量时）。
- 规则见 `docs/rules/harness-design-gate.md`。
