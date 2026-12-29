# 调研与决策：H5 Outbox Dispatcher 与配置变更通知

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/08-事件持久化与恢复.md`（Outbox、游标/重试/去重、事务提交后投递）、`docs/design/harness/14-配置中心与执行环境.md`（ConfigChanged Outbox 与缓存失效）、`docs/design/harness/12-重构路线图与验收门槛.md`（H5：Outbox dispatcher 待补）、`docs/design/harness/01-总体架构与接口目录.md`（Outbox/Projection 端口）
- 关联规则：`AGENTS.md` 第 2、3、7、9、10 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已按方案 A 实施完成，确定性测试与全量门禁通过，用户已验收（2026-12-29）**（选项工具结果见 §8，实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. **SQLite Outbox Dispatcher**：扩展现有 `outbox_events` 表（`attempts`、`available_at_ms`、`last_error`、`dead_at_ms`，保留 `dispatched_at_ms` 与索引），新增 `OutboxHandler`/`OutboxDispatcher` 端口与 `DefaultOutboxDispatcher`：按 `available_at_ms <= now` 批处理待投递事件，按 `topic` 路由到零个或多个处理器；首版提供 `ConfigChangeNotifier`（`config.changed` → `tokio::sync::broadcast`，供 Core/UI/测试订阅）。
  2. **重试/退避/死信**：处理器失败按 `attempts` 递增与指数退避（`base * 2^(attempts-1)`，上限 `max`）写回 `available_at_ms`/`last_error`；达到 `max_attempts` 进入死信（`dead_at_ms` 非空，不再自动投递）；未知 topic 记录告警与 `outbox.unknown_topic` 指标后标记已处理，不阻塞队列；崩溃重启后自动继续投递（at-least-once，处理器必须幂等）。
  3. **配置与生命周期**：新增 6 条 `outbox.*` 配置（`enabled`/`poll_interval_ms`/`batch_size`/`max_attempts`/`retry_base_delay_ms`/`retry_max_delay_ms`，配置总数 112 → 118），进入 `HarnessSettings`/`RuntimeConfig`/单一 baseline 种子；`CoreService` 持有 dispatcher 与 `ConfigChangeNotifier`，提供 `subscribe_config_changes()`、`dispatch_outbox_once()` 与 `outbox_dispatcher()`；CLI `serve` 启动 `run_outbox_worker` 并与关闭信号联动（对齐 Cron worker）。
  4. **测试**：仓储 due/mark_retry/mark_dead/dispatched 过滤；dispatcher 成功/多 handler/失败退避/死信/未知 topic/幂等边界；CoreService 订阅 `config.set` → `dispatch_outbox_once()` → 收到事件；worker 生命周期；配置默认/覆盖/范围校验；全部确定性（无真实网络/模型）。
  5. **范围控制**：本批只实现 Outbox dispatcher 与 `config.changed` 通知；不实现 `UnitOfWork` 跨仓储端口重构、`Projection` 重建、迁移升级矩阵/备份导出（保留在 H5 后续），不新增外部队列依赖，不改变对外协议 DTO/schema（`PROTOCOL_VERSION` 保持 `2026-12-28.1`），内置工具保持 47。

## 1. 问题与约束

- 问题：现有 `outbox_events` 仅在配置写入（`config.set`/`unset`）时与 `config_values`/`config_history` 同事务插入，但没有任何消费者：事件永久停留在 pending，`list_pending/mark_dispatched` 只有测试调用；配置变更无法通知运行中的 Core/客户端，也没有重试、退避、死信或 worker 生命周期。设计 08 明确要求“事务提交后由 dispatcher 投递，游标/重试/去重；推送失败不影响已提交状态”。
- 目标：在不破坏现有事务原子性的前提下，建立可靠、可重试、可观测的 Outbox 投递层，并让 `config.changed` 真正被投递与订阅。
- 非目标：分布式/多进程 exactly-once；外部消息代理（Kafka/Redis/NATS）接入；`UnitOfWork` 跨仓储事务抽象重构；`Projection` 重建；配置热加载到已构建的 Harness（本批只提供订阅通道，后续可在收端触发重载）；迁移升级矩阵与备份导出。
- 不可违反的不变量：
  1. SQLite 是唯一真相源；Outbox 写入必须继续与配置历史/值在同一事务（不改为双写或独立队列表）。
  2. 投递语义为 **at-least-once**：外部副作用/处理器必须幂等；处理成功后 `mark_dispatched`，崩溃在“处理成功但未标记”窗口会重投，必须可接受。
  3. 投递失败不得回滚已提交配置；失败仅更新 Outbox 行状态，按退避重试直至死信。
  4. 不新增通用依赖；复用现有 SQLite/SeaORM、`tokio::sync::{broadcast, watch}`、`Clock`、`TelemetrySink`、单写者 SQLite 连接。
  5. 日志/错误/遥测不得包含配置明文值或完整载荷；仅记录 topic、event id、handler 名、脱敏/截断的错误摘要。
  6. 开发期不做内部兼容：`OutboxRepository` 方法名/签名破坏性演进（`list_pending` → `list_due`、`mark_dispatched` 增加时间参数等），同步替换全部调用方与测试，不保留兼容别名。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查并记录；`goose` 按用户要求降权，`system-prompts-leaks` 仅作生产 schema 语料。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低 | `aider/coders/base_coder.py`、`aider/main.py` | 单进程请求循环，无持久事件/Outbox；历史由 Git 与聊天文件承载 | Python | **不采用**：无对应机制 |
| claude-code | `ff48a07d3757` | 低 | `mods/types/claude-code.d.ts`、`CHANGELOG.md` | Hook/事件与命令生命周期丰富，但未检索到持久 Outbox/投递游标实现 | TypeScript 类型/变更日志 | **不采用**：Outbox 属服务端持久化职责 |
| cline | `9989d14323e8` | 低 | `sdk/packages/shared/src/hooks/events.ts`、`sdk/packages/core/src/runtime/*` | Hook 事件与工具运行时；无独立 Outbox 表/重试投递器 | TypeScript | **不采用** |
| codex | `c38deaad7415` | 低 | `codex-rs/core/src/state/*`、`codex-rs/core/src/session/turn.rs`、`codex-rs/rollout/*` | 运行快照/rollout 轨迹 + 状态恢复；未检索到 outbox 表 | Rust；快照/恢复测试 | **不采用**：以快照恢复为主；借鉴“状态与轨迹分离、只持久化已提交状态” |
| crush | `815e0190c71d` | 低 | `internal/agent/agent_background.go`、`internal/pubsub/*`、`internal/ui/notification/*` | 内存 pubsub 通知 + 后台任务完成报告；非持久 Outbox | Go | **不采用**：内存通知在崩溃时丢失，不满足 Outbox 持久投递 |
| deepseek-harness | `e018ed8b99ec` | 相关 | `packages/jobs/jobs-local/src/{pump,ring,events}.ts`（有界环/泵/结算）、`packages/core/agent/src/runtime-types.ts`（`inject`、`agent/turn-stopping`、durable inbox 语义） | 有界输出环、后台任务结算与泵；事件/队列与主循环解耦 | TypeScript；pump/ring 单测 | **采用**：后台任务与外部效果在事务外、有界缓冲/结算清晰；**不采用**：其 Cordis 事件框架 |
| gemini-cli | `65067659da4d` | 低 | `packages/core/src/scheduler/*`、`packages/core/src/hooks/types.ts` | 工具/模型 Hook 与调度；无持久 Outbox | TypeScript | **不采用** |
| goose | `bdaead165409` | 按用户要求降权 | `documentation/docs/guides/context-engineering/hooks.md` | Go 插件 Hook 文档；无 Outbox | Go | **不采用**（用户明确不作为主要参考） |
| grok-build | `2bdd1d6a6369` | 相关 | `crates/codegen/xai-grok-tools/src/implementations/grok_build/scheduler/occurrence_journal.rs`（持久 one-shot removal receipts + restart reconciliation，版本/generation 校验）、`types.rs` | 持久收据 + 重启对账；将“需持久化/定时器抑制”作为纯计划，状态变更留给 actor | Rust；occurrence_journal 测试 | **采用**：重启恢复扫描 pending/收据、状态机防重复；**不采用**：其 scheduler actor/版本模型 |
| minimax-code | `83d6ef829e74` | 相关（旁证） | `packages/shared/src/local-runtime-logging/metric-registry.ts:1335-1337`（telemetry outbox 超限丢弃指标 `outbox_full`/`write_failed`） | 遥测 Outbox 有界行数，超限丢弃并度量；任务成功不被遥测写入失败拖垮 | TypeScript | **采用**：Outbox/遥测失败与主流程隔离、超限/失败可观测；**不采用**：遥测场景的丢弃策略（我们的业务 Outbox 用死信而非直接丢弃） |
| openclaude | `02223d95c6c8` | 相关 | `src/utils/teammateMailbox.ts`（文件 inbox + 锁、消息类型）、`src/utils/swarm/inProcessRunner.ts`（idle/消息消费） | 持久邮箱 + 文件锁；消费后更新状态；团队消息投递 | TypeScript/Bun；单测 | **采用**：先持久入箱再唤醒、消费幂等边界；**不采用**：文件锁/JSON inbox（SQLite 单写者更简单可靠） |
| opencode | `b12e47f12dbd` | 直接相关 | `packages/core/src/session/inbox.ts`（SQLite `session_inbox`，promote/cancel/claim）、`packages/core/src/session/doorbell.ts`（`time_suspended`/`doorbell` 两列状态机，崩溃恢复：要么保留 claim 要么保留 ringing）、`packages/core/src/session/sql.ts` | 单事务内移动队列项；持久门铃状态区分 idle/ringing/draining；崩溃不丢唤醒 | TypeScript/Effect；SQLite/Drizzle；单测 | **采用**：事务内状态迁移 + 崩溃恢复语义、单写者 SQLite + 轮询/唤醒；**不采用**：Effect 运行时与 session 级 doorbell 复杂状态 |
| openhands | `d013c64a6b05` | 低 | `src/types/agent-server/core/events/hook-execution-event.ts` | Hook 执行事件可观测字段；无 Outbox 实现 | 前端事件类型 | **不采用** |
| pi | `a6f957f279b5` | 直接相关 | `packages/durable/docs/spec.md`（不变量：Session 原子提交；只有已提交状态可观察；外部副作用不在变更事务内运行；提交持久化后按 line 顺序发布一次；重开恢复）、`packages/durable/src/harness/inbox.ts`（会话 inbox 文档/边界选择）、`docs/group-commit.md` | 原子提交 + 提交后发布 + 重开恢复；外部效果与存储分离；分组提交 | TypeScript；durable spec/测试 | **采用**：Outbox 与业务写入同事务、外部处理不在事务内、持久化后再标记/发布、重开扫描恢复；**不采用**：完整 Chord/Session 引擎 |
| qwen-code | `b41dd7011df8` | 低 | `packages/core/src/hooks/asyncHookRegistry.ts`、`packages/core/src/hooks/hookRunner.ts` | 异步 Hook 执行/注册；无持久 Outbox | TypeScript | **不采用** |
| rig | `96958b725c2c` | 低 | `crates/rig-agent/src/agent/hook.rs`、`crates/rig-ecs/src/session_log.rs` | 生命周期 Hook/会话日志；无 outbox 投递器 | Rust | **不采用**：不引入框架 |
| system-prompts-leaks | `b805324127e6` | 直接相关（生产 schema 语料） | `Meta/muse-agent/skills/muse_db/references/tables/scheduler.delivery_outbox.md` | 生产 `scheduler.delivery_outbox`：`delivery_key` PK、`payload_json`、`state`、`dispatch_boot_generation`、`attempt_count`（默认 0）、`next_attempt_at_utc`、`last_error`、`created_at_utc`/`updated_at_utc`、`delivered_at_utc`；调度结果持久投递 | 生产 DB schema 文档（只读语料） | **采用**：attempt_count/next_attempt_at/last_error/delivered_at 字段模型与状态语义；**不采用**：其 boot generation 分布式字段（本地单进程不需要） |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | Transactional Outbox 模式权威说明 | `https://microservices.io/patterns/data/transactional-outbox.html`（HTTP 200） | Chris Richardson，Pattern 页 | 业务事务内原子写 DB + outbox；独立 message relay 轮询/CDC 投递；至少一次投递，消费者需幂等；避免 2PC/双写 | §1 不变量、§7 方案 A |
| 2026-12-29 | Debezium Outbox Event Router 文档 | `https://debezium.io/documentation/reference/stable/transformations/outbox-event-router.html`（HTTP 200） | Debezium stable 文档 | 通过 CDC 读取 outbox 表（id/aggregate/topic/payload）投递；强调避免双写、顺序与幂等边界 | §3/§7：本地单进程采用 SQLite 轮询 dispatcher，不引入 Kafka Connect |
| 2026-12-29 | Sagas 论文元数据 | `https://api.crossref.org/works/10.1145/38713.38742`（HTTP 200） | Garcia-Molina & Salem，SIGMOD 1987，DOI 10.1145/38713.38742 | 长事务拆分为可补偿子事务；异步外部效果需补偿/幂等而非分布式事务 | §5 理论映射：at-least-once + 幂等处理器 + 死信 |
| 2026-12-29 | Rust 后台任务队列候选 | `https://crates.io/api/v1/crates/apalis`、`.../apalis-sqlite`、`.../effectum`、`.../outbox-pattern-processor` | `apalis 1.5.0`（MIT OR Apache-2.0，1,799,934 下载，2026-12-19）；`apalis-sqlite 1.5.0`（MIT，95,405 下载）；`effectum 0.7.0`（MIT OR Apache-2.0，22,882 下载，2024-07-23）；`outbox-pattern-processor 0.4.1`（14,682 下载） | apalis 成熟但使用独立 job 存储/`sqlx` 事务，难与现有 SeaORM 业务事务原子写同表；outbox crates 规模小/偏 Postgres；effectum 维护较旧 | §6 组件矩阵：不新增依赖，扩展现有 Outbox 表与端口 |
| 2026-12-29 | 外部框架最新提交核对 | `git ls-remote <repo> HEAD`（同前次 s20 检索） | AgentScope `311c87d9855f`、LangGraph `b792412387b6`、OpenAI Agents SDK `3507c80d4158`、PydanticAI `d13e8a1892a7`、Mastra `d4e5ca952191`、Agent Framework `0a4e3ab5584a` 等 | 各框架最新 HEAD 与前次一致；AgentScope/PydanticAI/Mastra 已 fetch 最新源码用于对比 | §4 外部框架对比 |
| 2026-12-29 | LangGraph 持久化/检查点 | `https://docs.langchain.com/oss/python/langgraph/persistence`（HTTP 200） | LangGraph `b792412387b6` | checkpointer 提供短期记忆，store 提供长期记忆；支持会话续跑、interrupt 恢复与失败恢复；非 outbox 重试模型 | §4 对比：状态检查点 vs 事件 Outbox |
| 2026-12-29 | Mastra 持久工作流/处理器 | `https://mastra.ai/docs/workflows/overview`（HTTP 200） | Mastra `d4e5ca952191` | 运行期持有 storage lease 并后台续约，`restart()` 拒绝接管未过期租约的运行（`WORKFLOW_RESTART_RUN_OWNED`），`recovery.durableAgents` 路径支持恢复；无 outbox 表 | §4 对比：可恢复执行/租约 vs at-least-once 投递 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同。

| 框架/项目 | 版本/提交 | 持久化/投递机制 | 依赖/组件 | 优势 | 代价/风险 | 对开放创意适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `311c87d9855f` | `app/message_bus` 三模式：drain queue（单消费者 ack-on-read + TTL）、replay log（多消费者独立游标 + trim/TTL）、transient broadcast；`InboxMiddleware` 每推理步最多 drain 100 条注入上下文；存储与实时总线明确分离；权限/收件箱有 durable/lease 测试 | Python；Redis/内存总线；SQL storage | 明确区分持久存储与实时总线；消费者语义清晰；drain 有界 | 多消费者语义依赖 Redis/NATS；与本地 SQLite 单进程不同 | **采用**：投递消费边界、有限批量、存储与通知分离；**不采用**：Redis/多消费者协调 |
| PydanticAI | `d13e8a1892a7` | Durable Execution 委托给 Temporal/DBOS/Prefect/Restate/Hatchet 等引擎，journal 记录模型/工具调用，重放已完成的步骤；`ctx.enqueue`/`emit` 在重放时复用录制结果；单 Agent 仅绑定一个引擎 | Python；多 durable 引擎可选 | 崩溃恢复/重放语义成熟；外部效果与执行日志分离 | 引入外部引擎重；本项目需要 SQLite 本地闭包 | **采用**：at-least-once + 重放/幂等思想；**不采用**：外部 durable 引擎 |
| LangGraph | `b792412387b6` | Checkpointer/thread state 持久化 + interrupt 恢复 + graph 重放；不是事务 Outbox | Python/JS；LangChain 生态 | 图状态检查点与 human-in-the-loop 成熟 | 无业务表 + outbox 原子写模式；图架构与本项目单循环不同 | **不采用**：仅借鉴“持久游标/恢复”概念 |
| Mastra | `d4e5ca952191` | Durable workflows + storage lease/restart 恢复（`recovery.durableAgents`、`WORKFLOW_RESTART_RUN_OWNED`）+ processor 状态快照；无 outbox 投递表 | TypeScript/Effect | 运行租约/续约、工作流恢复与 processor 管线 | TS 运行时；无 outbox；租约面向工作流运行而非事件投递 | **不采用**（本地单写者 SQLite 不需要分布式运行租约） |
| Microsoft Agent Framework | `0a4e3ab5584a` | Agent middleware/hooks + hosted sessions/workflows；无本地 SQLite outbox 模型 | .NET/Python | 拦截点与 hosted session 完整 | 非本地单写者 SQLite 架构 | **不采用** |
| OpenAI Agents SDK | `3507c80d4158` | Sessions（SQLite/Redis 等）保存会话历史；无 outbox | Python | 会话存储简单 | 无业务事务 outbox/重试语义 | **不采用** |
| rig-core | `9c6b251045f5` | AgentHook/AgentRun + cassette；无 outbox | Rust | Rust 生态成熟 | 无持久投递队列 | **不采用** |
| Semantic Kernel / CrewAI / LlamaIndex / Haystack | 最新 HEAD 同前 | 过滤/钩子/工作流/pipeline 组件；无对应本地事务 Outbox 机制 | .NET/Python 等 | 各自领域成熟 | 与本地 SQLite outbox 诉求不匹配 | **排除**（记录理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Sagas（DOI 10.1145/38713.38742） | Garcia-Molina & Salem, SIGMOD 1987 | 长事务拆成可补偿子事务；跨系统一致性靠补偿与幂等而非分布式锁 | Outbox 投递采用 at-least-once + 幂等处理器 + 重试/死信；不承诺 exactly-once；处理器失败不回滚已提交配置 | 论文面向分布式事务补偿；本项目单 SQLite 实例，不需要 saga 编排日志 |
| Transactional Outbox Pattern | Chris Richardson, microservices.io | 业务写与 Outbox 同事务，独立 relay 投递，消费者幂等 | 保持 `config_values`/`config_history`/`outbox_events` 同事务；`DefaultOutboxDispatcher` 作为 relay；`ConfigChangeNotifier` 幂等广播 | 面向微服务消息代理；本项目为本地单进程 SQLite 轮询 worker |
| Debezium Outbox Event Router | Debezium 官方文档 | CDC 读取 outbox 行并路由；避免双写；消费者需处理重复与顺序 | 采用“outbox 表 + 单独投递器”结构；失败写回状态而不是阻塞原事务；记录 at-least-once 语义 | 不引入 Kafka Connect/Debezium，本地无 CDC 基础设施 |
| Pi Durable Spec 不变量（工程规范） | Earendil Works, 2026 | 只有已提交状态可观察；外部效果不在变更事务内运行；持久化后按序发布；重开可恢复 | Dispatcher 在事务外运行；`mark_dispatched` 仅在 handler 成功后；启动 worker 自动扫描 due 行 | 完整 durable 引擎的提交/分组提交/信号系统超出本批 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| 现有 SQLite + SeaORM 2 + `outbox_events` | 现有 workspace（SeaORM 2.0.4） | MIT/Apache-2.0 | 全项目持久化基础 | 当前 HEAD | 活跃；单写者 WAL | 需扩展列与仓储方法 | 已有 persistence_ddd/配置测试 | 与 `config_values`/`config_history` 同事务，零新依赖 | **复用并扩展** |
| `apalis` + `apalis-sqlite` | 1.5.0 | MIT OR Apache-2.0 / MIT | apalis 1.8M 下载、apalis-sqlite 95k 下载 | 2026-12/2026-12 | 活跃 | 后台任务队列、worker、重试；独立存储表与 `sqlx` 事务，不能与现有 SeaORM 业务写共享事务（需双写或替换持久化） | 文档/测试完善 | 与“业务事务 + outbox 同表原子写”核心不变量冲突，且引入新依赖/运行时 | **不采用**（矩阵记录原因） |
| `effectum` | 0.7.0 | MIT OR Apache-2.0 | 22.8k 下载 | 2024-07-23 | 维护节奏较旧 | SQLite 持久 job 队列，独立表模型 | 一般 | 同上，无法原子写入现有 outbox/配置事务 | **不采用** |
| `outbox-pattern-processor` | 0.4.1 | 以 crates.io 为准（MIT 类） | 14.7k 下载 | — | 社区小项目，偏 Postgres/外部 relay | 通用 outbox 处理框架 | 较少 | 与现有 SeaORM/SQLite 仓储和 topic schema 不匹配 | **不采用** |
| 现有 `tokio::sync::{broadcast,watch}` | Tokio 1.54.1 | MIT | 全生态采用 | 现有锁定 | 活跃成熟 | 进程内通知/关闭信号（不负责持久化） | 现有测试 | 与 `ConfigChangeNotifier`、worker 关停完全匹配 | **复用（无新增依赖）** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：扩展 SQLite Outbox + 自研端口/Dispatcher + 配置通知 + CLI worker**
   - `outbox_events` 增加 `attempts`/`available_at_ms`/`last_error`/`dead_at_ms`；`OutboxRepository` 提供 `list_due`/`mark_dispatched`/`mark_retry`/`mark_dead`/`get`。
   - `OutboxHandler`/`OutboxDispatcher` 端口 + `DefaultOutboxDispatcher`（topic 路由、多 handler、成功标记、指数退避、死信、未知 topic 告警放行、遥测）；`ConfigChangeNotifier`（`config.changed` → `broadcast`）；`CoreService` 订阅/手动 dispatch 接口；CLI `serve` 启动 `run_outbox_worker`；6 条 `outbox.*` 配置（112→118）。
   - 代价：改 baseline schema、更新 `OutboxRepository` 调用方（`persistence_ddd` 测试、config 写入路径）、新增 worker 生命周期；无新依赖。
   - 收益：真正落地设计 08/14 的 Outbox 交付闭环、失败重试与死信可观测、配置变更可订阅、崩溃后可恢复。
2. **方案 B：接入 `apalis-sqlite` 作为通用任务队列**
   - 使用成熟队列 crate 替换自研 dispatcher。
   - 代价：队列表/事务与现有 SeaORM 配置事务分离，破坏“业务写 + outbox 同事务”的原子性（要么双写、要么迁移配置持久化）；引入新依赖与 worker/迁移体系。
   - 收益：现成重试/worker；对本地 outbox 语义过重且不满足核心不变量。
3. **方案 C：配置写入后进程内直接广播，不做持久 Outbox/重试**
   - `ConfigService::set` 成功后直接触发内存通知。
   - 收益：改动最小；代价：崩溃/失败时丢失通知，无重试/死信/游标，`outbox_events` 继续堆积，违背设计 08 与审计/恢复要求。

### 7.2 推荐方案

- 推荐 **方案 A**：在现有 `outbox_events` 上最小扩展即可获得持久、可重试、可观测的投递语义，保持 SeaORM 事务与单一 SQLite 真相源；配置变更通知成为首个真实消费者。
- 默认配置：`outbox.enabled=true`、`poll_interval_ms=1000`、`batch_size=32`、`max_attempts=5`、`retry_base_delay_ms=500`、`retry_max_delay_ms=30000`（全部进入配置中心，范围校验 + `base <= max`）。
- 放弃 B 的原因：无法与现有业务事务原子写同表，违背 Outbox 核心不变量且引入重复持久化栈。
- 放弃 C 的原因：不满足持久、重试、死信与恢复设计，属于演示实现。
- 自研边界：仅领域编排（投递状态机、退避、路由、幂等/死信约定、配置变更订阅）与 SeaORM 适配；复用 Tokio/SeaORM/现有配置与遥测端口，不引入外部队列/分布式组件。

## 8. 用户确认

- 确认方式：2026-12-29 调用选项式 `message_user__request_user_input` 提交 3 个问题（Q1 方案 A/B/C；Q2 未知 topic 处理：告警后标记已处理 / 重试至死信 / 直接拒绝启动；Q3 配置变更通知：进程内 broadcast 订阅 / 仅日志遥测 / 新增 RPC 推送）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项——方案 A；未知 topic 告警后标记已处理；`config.changed` 采用 CoreService 进程内 `tokio::sync::broadcast` 订阅（不改 RPC 协议）。
- 关联 ADR：`docs/adr/0014-outbox-dispatcher.md`（提议，待用户验收）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - `harness/outbox/`：`mod.rs`、`types.rs`（topic 常量、`OutboxDispatchReport`、`OutboxHandlerError`、`OutboxError`）、`settings.rs`（`OutboxSettings` 与默认值/校验）、`ports.rs`（`OutboxHandler`、`OutboxDispatcher`）、`dispatcher.rs`（`DefaultOutboxDispatcher`、退避/死信/路由）、`config_change.rs`（`ConfigChangeNotifier` + handler）、`worker.rs`（`run_outbox_worker`）。
  - 持久化：`domain/models.rs` 扩展 `OutboxEvent`（attempts/available_at_ms/last_error/dispatched_at_ms/dead_at_ms）；`domain/repositories` 的 `OutboxRepository` 改为 due/claim/retry/dead 接口；`entities/outbox_event.rs`、`mappers/outbox.rs`（新增）、`baseline/run_state.rs`（列与索引）、`repositories/outbox.rs`（SeaORM 实现）；配置写入仍同事务写 outbox，不改变 `insert_config_outbox` 语义（新列默认值）。
  - 配置：`config_system/{constants,mod}.rs`（6 个键）、`seeds/outbox.rs` + `seeds/mod.rs`（配置总数 112→118）、`harness/settings/{constants,model,error}.rs`、`runtime_config/resolver/base_settings.rs`。
  - 装配/服务/CLI：`rpc/service.rs` 构造 `ConfigChangeNotifier` + `DefaultOutboxDispatcher`，暴露 `subscribe_config_changes`/`dispatch_outbox_once`/`outbox_dispatcher`；`crates/oc-cli/src/main.rs` 的 `run_serve`/`run_server` 启停 `run_outbox_worker`（`outbox.enabled` 控制）。
  - 测试：`src/testing/outbox.rs`（退避计算/设置校验/报告聚合/错误截断）、`tests/outbox_dispatcher.rs`（仓储 + dispatcher 成功/多 handler/失败重试/死信/未知 topic/CoreService config.set 订阅/worker 生命周期/`outbox.*` 配置默认与覆盖与校验）、`tests/persistence_ddd.rs` 更新 Outbox 调用与状态断言、既有回归。
- 失败/取消/恢复/并发/安全语义：
  1. 成功：所有匹配 handler 返回 Ok → `mark_dispatched(id, now)`；telemetry `outbox.dispatched`（attrs topic/handler 计数）；事件不再被 `list_due` 返回。
  2. 失败：任一 handler 失败 → `attempts+1`；若 `< max_attempts` → `mark_retry(id, attempts, now+delay, sanitized_error)`（`delay = min(base * 2^(attempts-1), max)`），telemetry `outbox.retried`；达到/超过 `max_attempts` → `mark_dead(id, attempts, now, sanitized_error)`，telemetry `outbox.dead`；错误摘要截断（≤512 chars）且不包含 payload。
  3. 未知 topic：无 handler 匹配 → `mark_dispatched(id, now)` + warn + telemetry `outbox.unknown_topic`，避免阻塞队列；文档声明未来新增 handler 不会补投历史未知事件（需重新走配置写/迁移）。
  4. 崩溃/重启：`list_due` 只按持久列筛选，worker 启动即扫描；处理成功但未标记的窗口会重投（at-least-once）；`ConfigChangeNotifier` 广播无状态、重复事件幂等；handler 必须幂等（协议/文档）。
  5. 并发：SQLite 单写者 + 单 worker；`dispatch_once` 可能被多个调用并发触发（测试/CLI），依靠 `mark_dispatched/mark_retry` 行更新不产生持久重复状态；不承诺并发调用间 exactly-once；处理器需幂等；不跨 `.await` 持 `std::sync::Mutex`。
  6. 安全：事件 payload 仅在 handler 内使用；日志/错误/指标仅含 topic/id/handler/截断错误；`ConfigChangeNotifier` 的广播接收者由 Core/宿主控制，不写入日志；不新增网络/子进程。
- 不采纳项：方案 B/C；外部消息队列/Redis/NATS/Kafka Connect；`UnitOfWork` 重构；Projection 重建；迁移升级矩阵/备份导出；RPC 推送协议（本批仅 Rust 订阅 API，不改变协议）。

## 10. 验收与回归计划

- 验收标准：
  1. `outbox_events` 新列与索引进入单一 baseline；`config.set`/`unset` 仍在同一事务写 `config_values`/`config_history`/`outbox_events`（新字段默认 pending/attempt 0/available 0/dead null）。
  2. 仓储：`list_due(now, limit)` 只返回 pending 且 `available_at_ms <= now` 的事件（按 id 排序）；`mark_dispatched` 后不再返回；`mark_retry` 写入 attempts/available_at_ms/last_error 且未到期不返回、到期返回；`mark_dead` 后永不返回；`get` 可读状态。
  3. Dispatcher：成功调用所有匹配 handler 并标记已投递；一个 handler 失败则同事件重试并退避（指数增长封顶）；达到 `max_attempts` 进入死信不阻塞后续事件；未知 topic 告警并标记已处理；多 handler 顺序处理；报告计数正确；telemetry 指标记录。
  4. 配置变更闭环：`CoreService` 订阅者收到 `config.set` 产生的 `config.changed` 事件（payload 含 config_key/scope_type/scope_id/version/value），且事件最终标记 dispatched；`outbox.enabled=false` 时 worker 不启动；手动 `dispatch_outbox_once` 可用。
  5. Worker：启动后按 poll interval 处理 due 事件；收到关闭信号后退出且不留孤儿任务；处理错误只记录不崩溃。
  6. 回归与边界：配置总数 118、内置工具 47、`PROTOCOL_VERSION`/schema 不变；全部既有测试与 `cargo xtask check` 通过；生产文件 ≤400 行、测试 ≤500 行、生产函数体 ≤50 行。
- 测试层级与失败路径：
  - 白盒 `src/testing/outbox.rs`：退避公式/上限、`OutboxSettings::validate` 范围与 base<=max、错误摘要截断、报告汇总、topic 常量。
  - 仓储/Dispatcher `tests/outbox_dispatcher.rs`：list_due/mark_*、成功/失败重试/死信/未知 topic/多 handler/幂等重投；CoreService 订阅 config.changed；worker 启动/关闭。
  - 既有 `tests/persistence_ddd.rs`：适配 `list_due`/`mark_dispatched(id, now)` 并断言新字段默认值。
  - 配置 `tests/runtime_config.rs`：6 条 `outbox.*` 默认值、覆盖与非法范围拒绝。
- 可观测指标与回滚：新增 telemetry 计数 `outbox.dispatched`/`outbox.retried`/`outbox.dead`/`outbox.unknown_topic`；`outbox.enabled=false` 可完全关闭 worker（事件保留 pending），无需回滚数据库；开发期 baseline 破坏性更新，旧库按已有规则拒绝重建。

## 11. 实施结果与门禁（2026-12-29）

- 已按方案 A 落地：
  1. 领域/仓储：`OutboxEvent` 增加 attempts/available_at_ms/last_error/dispatched_at_ms/dead_at_ms；`OutboxRepository` 演进为 `list_due`/`get`/`mark_dispatched(id, now_ms)`/`mark_retry`/`mark_dead`；新增 `mappers/outbox.rs`、baseline 新列与复合 pending 索引；配置写入继续同事务写 `config_values`/`config_history`/`outbox_events` 并显式写默认状态列。
  2. Outbox 组件：`harness/outbox/` 完成 `OutboxSettings`（范围 + base<=max 校验）、`OutboxHandler`/`OutboxDispatcher` 端口、`DefaultOutboxDispatcher`（主题路由、多 handler、指数退避封顶、死信、未知 topic 告警标记、错误摘要 512 截断/控制字符清理、telemetry）、`ConfigChangeNotifier`（`config.changed` → 容量 64 进程内 broadcast）、`run_outbox_worker`（启动即投递、单轮错误隔离、关闭信号退出）。
  3. 装配：`CoreService` 构造唯一 notifier + dispatcher（默认注册 notifier handler），新增 `subscribe_config_changes()`/`dispatch_outbox_once()`/`outbox_dispatcher()`/`register_outbox_handler()`；`CoreInitError::Outbox`；CLI `serve` 在 `outbox.enabled=true` 时启动 worker 并在退出时等待其收尾。
  4. 配置：新增 `seeds/outbox.rs` 6 条配置（enabled/poll_interval_ms/batch_size/max_attempts/retry_base_delay_ms/retry_max_delay_ms），配置总数 112 → 118；`HarnessSettings.outbox` 与 `RuntimeConfig` 解析/校验贯通；内置工具保持 47；无协议 DTO/schema 变更，`PROTOCOL_VERSION` 保持 `2026-12-28.1`；无新增依赖。
  5. 语义：at-least-once，处理器必须幂等；失败只写回 Outbox 状态，不影响已提交配置；死信保留 `last_error` 供诊断；未知 topic 不阻塞队列且不补投历史事件。
- 测试与门禁结果：
  - 白盒 `testing::outbox` 4 项、`tests/outbox_dispatcher.rs` 5 项（CoreService config.set → 订阅者收到 config.changed、失败指数退避与死信、多 handler/未知 topic、worker 启停、outbox 配置解析/非法值/跨字段拒绝）、`tests/persistence_ddd.rs` 2 项全部通过；全量 `cargo test --workspace --offline --exclude oc-sandbox-native` 通过。
  - `cargo xtask check` 全量通过（含 `cargo fmt`、`clippy -D warnings`、schema 检查、全量测试含 `oc-sandbox-native` 3 项、doc 构建）；`git diff --check` 通过。
  - 规模检查：本轮改动生产 `.rs` 均 ≤400 行、测试 `.rs` 均 ≤500 行、生产函数体均 ≤50 行（`create_outbox_table` 已拆分列/索引辅助）。
- 未实现（留后续）：跨仓储 `UnitOfWork`、Projection 重建、配置热加载到运行中 Harness、迁移升级矩阵/备份导出、外部消息代理与 RPC 推送。
