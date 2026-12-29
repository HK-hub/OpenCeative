# 调研与决策：H5 UnitOfWork 跨仓储事务与 SessionSummary 事件投影

- 日期：2026-12-29
- 关联需求/设计：`docs/design/harness/08-事件持久化与恢复.md`（UnitOfWork 事务边界、Projection 重建、跨表原子写入、事件序号与游标）、`docs/design/harness/12-重构路线图与验收门槛.md`（H5：`UnitOfWork/Projection 待补`）、`docs/design/harness/01-总体架构与接口目录.md`（持久化端口目录）
- 关联规则：`AGENTS.md` 第 2、3、7、9、10 节；`.agents/skills/technical-selection-research/SKILL.md`
- 状态：**已按方案 A 实施完成，确定性测试与全量门禁通过，用户已验收（2026-12-29）**（选项工具结果见 §8，实施结果见 §11）
- 调研结论（推荐方案 A）：
  1. **`UnitOfWork` 跨仓储事务端口**：在 `domain::repositories` 定义 `UnitOfWork`/`UnitOfWorkFactory`/`CommitReceipt`/`with_unit_of_work`；SQLite 适配器通过「连接句柄 `SqliteConn` = 连接池或外部事务」让全部 SeaORM 仓储在池模式（自管事务）与事务模式（共享外层事务、`begin()` 退化为 SAVEPOINT）下复用同一套实现；`Repositories` 增加 `unit_of_work` 工厂。
  2. **AgentLoop 真实接入**：turn 启动（用户消息 + `TurnStarted` + 快照）、文本响应（助手消息 + `AssistantMessage` + 快照）、`complete_turn`/`finish_cancelled`/`finish_failed`（终态事件 + 快照）、`persist_partial_response`（部分输出 + 事件）、工具结果（工具消息 + 快照）改为同一事务提交；失败自动回滚并透传错误。
  3. **`Projection` 端口与 `SessionSummary` 投影**：领域层提供纯折叠函数 `apply_event(&mut SessionSummary, &Event)`（确定性、幂等、序号连续校验）；持久化提供 `SessionSummaryRepository`（`session_summaries` 表，含 `schema_version` 与 `last_event_seq` 水位）；`Projection` 端口提供 `apply`/`rebuild_session`/`rebuild_all`。事件写入的统一咽喉 `append_event_in_connection` 在同一事务内同步折叠投影，所有既有事件路径（会话创建、controller、压缩、driver、工具执行器、子代理）自动生效。
  4. **检查点与重建**：`session_summaries` 保存 `schema_version`；版本不匹配或行缺失时由 `apply_event_in_connection` 直接按事件日志重建（吸收 DeepSeek Harness `session-projection-cache` 的 `stateVersion` 失效语义），`rebuild_session` 分页重放事件并可修复任意损坏行；`rebuild_all` 报告会话/事件计数。
  5. **对外可消费**：新增协议方法 `session.summary`（`SessionIdParams` → `SessionSummaryResult`），读取投影；缺失或版本过期时先重建再返回，会话不存在返回 `NOT_FOUND`；`PROTOCOL_VERSION` 提升为 `2026-12-29.2` 并重生成 schema/TS 类型。
  6. **范围控制**：不引入 `cqrs-es`/`es-entity`/`eventstore` 等事件溯源框架；不新增通用依赖（仅将 SeaORM 已传递依赖的 `async-trait 0.1.92` 提升为直接依赖以适配 `ConnectionTrait`）；不改动事件 DTO 与既有方法语义；内置工具保持 47；工具结果消息与 `ToolCallCompleted` 事件的严格同事务留待调整 `ToolExecutor` 契约（见 §9）。

## 1. 问题与约束

- 问题：
  1. 设计 08 要求的跨仓储事务边界 `UnitOfWork` 尚未落地：每个仓储各自 `begin()/commit()`，driver 的「消息 + 事件 + 快照」分多次事务提交，任一中间失败会留下半提交状态；应用层没有可组合的事务端口。
  2. 设计 08 的 `Projection`（事件日志 → 可重建读模型）完全缺失：会话没有可查询摘要（turn/工具/审批/压缩/子代理计数与最近事件水位），客户端只能自己拉全量事件重放。
  3. 配置、Outbox、压缩、会话创建已在仓储内部做到「同事务」，但无法扩展为跨聚合事务，也无法在事件写入路径统一维护读模型。
- 目标：
  1. 定义 `UnitOfWork` 端口与 SeaORM 适配器，使任意一组仓储写入可在同一 SQLite 事务内提交或回滚，并保留单写者连接池语义。
  2. 定义 `Projection` 端口与 `SessionSummary` 读写模型，事件写入同事务更新投影，支持版本失效与从事件日志重建。
  3. 让能力真实生效：AgentLoop 关键写入组走 `UnitOfWork`；客户端可经 RPC 读取会话摘要；测试覆盖原子性、回滚、幂等、乱序、版本失效与全量重建一致性。
- 非目标：
  1. 不做分布式事务/多写者/外部数据库适配（Postgres 等未来新增 Adapter 时复用同一端口）。
  2. 不引入事件溯源框架替换现有 SeaORM 聚合模型；不做快照压缩裁剪、迁移升级矩阵与备份导出（仍为 H5 后续）。
  3. 不重构 `ToolExecutor` 的事件写入契约（工具结果消息与 `ToolCallCompleted` 的严格同事务留待独立任务）。
  4. 不改变既有事件种类、事件 DTO 字段语义；不新增配置键。
- 不可违反的不变量：
  1. SQLite 是本地唯一真相源；连接池 `max_connections(1)` 单写者串行写语义不变；事务内所有写入必须落在同一连接。
  2. 事件序号 `(session_id, seq)` 单会话严格递增；投影 `last_event_seq` 必须与已折叠事件一致，禁止超前。
  3. 被 `UnitOfWork` 事务作用域仓储调用命中的仓储方法，必须复用外层事务而非另开新连接（否则单连接池会自锁）。
  4. 提交/回滚后事务单元不可复用；对已结束事务的仓储调用必须显式失败，不得静默写到池连接。
  5. 投影折叠必须是纯函数：同一事件序列在全量重放与增量折叠下产生逐字段一致的结果；重复应用同序号事件为幂等。
  6. 开发期不做内部兼容：`Repositories`、`Sqlite*Repository` 构造与 `StoreError` 为破坏性演进，同步替换全部调用方，不保留旧别名。

## 2. 本地参考 Agent 全量调研

快照日期：2026-12-29。全部 `references/` 项目均检查并记录；`goose` 按用户要求降权，`system-prompts-leaks` 仅作生产 Schema 语料。

| 项目 | 提交号 | 相关性 | 证据路径 | 设计模式/算法/数据结构 | 依赖/SDK/测试 | 可借鉴与不适用项 |
|---|---|---|---|---|---|---|
| aider | `5dc9490bb35f` | 低 | `aider/history.py`、`aider/io.py`、`aider/main.py` | 聊天历史写单一 Markdown 文件（`--chat-history-file`），无事务、无读模型、无投影 | Python；文件 I/O | **不采用**：无对应机制 |
| claude-code | `ff48a07d3757` | 低 | `mods/types/claude-code.d.ts`、`CHANGELOG.md` | 仓库为文档/集成类型，未检索到持久化事务或投影实现 | TypeScript 类型/日志 | **不采用**：属 Core 持久化职责，参考其 Hook/事件边界即可 |
| cline | `9989d14323e8` | 相关（投影边界） | `sdk/packages/core/src/hub/server/handlers/session-event-projector.ts`、`hub/server/hub-session-records.ts`、`runtime/host/history.ts` | 会话内部事件 → Hub 外层事件的投影函数（`projectSessionEvent` 按事件类型映射并发布），会话记录在 Hub 仓储读取 | TypeScript；单测 | **借鉴**：投影是「输入事件 → 稳定读侧表示」的纯映射，与传输层解耦；**不采用**：其 Hub 云端会话模型 |
| codex | `c38deaad7415` | 直接相关 | `codex-rs/state/src/runtime/backfill.rs`、`state/src/model/backfill_state.rs`、`state/src/runtime/thread_metadata.rs`、`state/src/sqlite/busy_retry.rs`、`state/src/sqlite.rs` | rollout 元数据回填：`backfill_state(status/last_watermark/last_success_at)` + 租约领取、按水位 checkpoint、`threads` 查询读模型；SQLite 写事务用 `BEGIN IMMEDIATE` + busy-retry 边界，迁移在同一事务执行 | Rust/sqlx；`sqlite_tests`/`backfill` 测试 | **借鉴**：从只追加日志回填查询读模型的「水位 + 状态 + 可重复执行」模型；事务边界只包单次原子写；**不采用**：其独立 rollout 文件体系与 busy-retry 重试（本项目单连接池已串行化） |
| crush | `815e0190c71d` | 相关（事务作用域） | `internal/session/session.go`（`Delete` 内 `db.BeginTx` + `q.WithTx(tx)` 多表删除，提交后才 `Publish`）、`internal/db/db.go`（sqlc `WithTx`） | sqlc 生成查询对象 + `WithTx(tx)` 派发事务作用域句柄；多表写在同一事务，提交后再发事件 | Go/sqlc/SQLite；测试齐全 | **借鉴**：事务作用域仓储对象模式（与 `SqliteConn` 思路一致）；提交后发布；**不采用**：Go/sqlc 生成体系 |
| deepseek-harness | `e018ed8b99ec` | 直接相关（核心参考） | `packages/session/session-projection/README.md`、`packages/session/session-projection-cache/README.md`、`packages/session/session-persistence-sqlite` | 投影注册表：`ProjectionDefinition{key, stateVersion, init, apply(同步 fold), wire}`；`apply` 对无关事件返回同一引用零下游工作；快照带 `asOfSeq` 水位；检查点缓存带 `ver`/`seq`，版本或 identity 不匹配即拒绝/重建；日志权威、缓存落后可自愈 | TypeScript（Cordis）；Vitest | **借鉴**：`stateVersion` 检查点失效语义、`asOfSeq` 水位、同步纯 fold、重放 = 折叠一致校验；**不采用**：Cordis 插件/JSON 文件缓存 |
| gemini-cli | `65067659da4d` | 低 | `packages/core/src/services/chatRecordingService.ts`（JSON 聊天记录、`saveSummary`） | 每会话 JSON 录制文件，按消息追加；无事件投影/事务 | TypeScript | **不采用**：文件录制模型不满足 SQLite 事务与重建要求 |
| goose | `bdaead165409` | 按用户要求降权 | `documentation/docs/guides/context-engineering/hooks.md` | 无事务/投影机制 | Go | **不采用**（用户明确不作为主要参考） |
| grok-build | `2bdd1d6a6369` | 相关 | `crates/codegen/xai-grok-session-events/src/{log.rs,tracker.rs,types.rs}`、`crates/codegen/xai-grok-session-search` | 每会话追加 `events.jsonl`（`EventWriter` 追加写、`EventTracker` 维护 turn/tool 运行状态），另有会话搜索 crate | Rust；事件测试 | **借鉴**：只追加事件 + 明确事件 schema；**不采用**：JSONL 文件日志（本项目 SQLite 事件表已是唯一真相源） |
| minimax-code | `83d6ef829e74` | 直接相关（事务内投影） | `packages/local-runtime-v2/src/service/session-system/messages/search-index/index-store.ts`（`createMessageSearchIndexObserver` 在写事务内同步索引 + `backfillMessageSearchBatch` 游标回填）、`messages/rewind/transaction.ts`（`db.transaction(..., {behavior:'immediate'})` 多表原子改写 + 幂等断言）、`infra/db/client.ts` | 写观察者（`MessageWriteObserver`）在消息写事务内维护派生索引；回填按 `backfilledThroughRowId` 游标分批自愈；rewind 事务内断言后缀一致并幂等 | TypeScript/Drizzle/SQLite；单测/集成测试 | **借鉴**：写路径同事务维护投影 + 游标分批回填；**不采用**：Drizzle 与 rewind 语义 |
| openclaude | `02223d95c6c8` | 低 | `src/history.ts`、`src/utils/teammateMailbox.ts` | 历史/邮箱以 JSON 文件持久化 + 锁 | TypeScript | **不采用**：文件持久化模型 |
| opencode | `b12e47f12dbd` | 直接相关（核心参考） | `packages/core/src/bus.ts`（`project()` 注释「Registers a projector run inside each event's commit」，持久事件写入前运行 projectors 并在同一事务写 `EventTable` + `EventSequenceTable`）、`packages/core/src/session/projector.ts`（`SessionProjector` 折叠 usage/time 到 session 行）、`session/search-index.ts`、`database/batch.ts` | 事件总线内置事务内 projector 注册；投影把 usage/tokens/time_updated 增量折叠回会话行；事件序号表与事件表同事务推进；聚合级锁串行化 | TypeScript/Effect/Drizzle/SQLite；单测 | **借鉴**：事件 + 投影 + 水位同事务提交；投影只做确定性增量更新；**不采用**：Effect 运行时与 Immer 草稿 |
| openhands | `d013c64a6b05` | 低（仅前端） | `src/api/event-service/event-service.types.ts`、`src/api/event-service/event-service.api.ts` | 本机快照仅含前端：通过 event-service API 消费会话事件；后端持久化实现不在快照内 | TypeScript/React | **不采用**：无后端持久化源码可对比 |
| pi | `a6f957f279b5` | 直接相关 | `packages/durable/docs/spec.md`（Session 原子提交多条记录/文档；只有已提交状态可观察；持久化后按序发布一次；重开可恢复）、`packages/durable/src/storage/sqlite/storage.ts`（`commit(batches)` 单事务、先校验后写、无 savepoint 依赖）、`packages/chord/test/store/outbox.test.ts` | 事务内多文档批量提交 + 提交后发布；提交前校验使事务原子；显式 outbox 与重开恢复 | TypeScript/SQLite；durable/chord 测试 | **借鉴**：事务边界「先校验后写、失败整体回滚、提交后才对外可见」；**不采用**：完整 Chord 文档引擎 |
| qwen-code | `b41dd7011df8` | 低 | `packages/core/src/telemetry/usage-history.test.ts`、`packages/core/src/utils/transcript-records.test.ts` | 与 gemini-cli 同源：会话记录/遥测以文件或内存为主；无事件投影/跨仓储事务 | TypeScript | **不采用** |
| rig | `96958b725c2c` | 相关（会话日志） | `crates/rig-ecs/src/session_log.rs`（变更暂存会话 outbox，内核保存时只追加记录；`restore` 重放）、`crates/rig-sqlite/src/lib.rs`（`conn.transaction()` 包多语句写） | 只追加会话日志 + 恢复重放；SQLite 侧显式事务边界 | Rust/SQLite；测试 | **借鉴**：只追加记录 + 重放恢复；**不采用**：rig-ecs 组件模型 |
| system-prompts-leaks | `b805324127e6` | 直接相关（生产 Schema 语料） | `Meta/muse-agent/skills/muse_db/references/tables/feed.preferences_projection.md`（`folded_through_ms` 折叠水位）、`agent.context_item_resume_projection.md`（`seq` 主键投影 + 安全屏障视图） | 生产投影表命名与字段：投影显式记录折叠进度水位与序号；对外提供受限视图 | 生产 DB schema 文档（只读语料） | **借鉴**：投影表用显式水位列（`last_event_seq`）与版本列；**不采用**：其安全屏障视图（本项目无外部查询面） |

## 3. 网络检索记录

检索日期：2026-12-29（Asia/Shanghai）。

| 日期 | 查询词/目的 | 来源 URL/文献 | 版本/提交/年份 | 关键结论 | 用于决策 |
|---|---|---|---|---|---|
| 2026-12-29 | SeaORM 事务 API 与嵌套事务语义 | `https://docs.rs/sea-orm/2.0.4/sea_orm/trait.TransactionTrait.html`（HTTP 200）；crate 源码 `sea-orm-2.0.4/src/database/transaction.rs` | SeaORM 2.0.4 | `DatabaseTransaction` 同时实现 `ConnectionTrait` 与 `TransactionTrait`，可被 `Arc` 共享；对其调用 `begin()` 生成 SAVEPOINT，`commit()/rollback()` 仅作用于该层；`Drop` 自动回滚 | §7 方案 A：`SqliteConn` 事务模式复用既有仓储 `begin/commit` 实现，外层由 `UnitOfWork` 统一提交 |
| 2026-12-29 | SeaORM 活跃度与成熟度 | `https://api.github.com/repos/SeaQL/sea-orm`、`.../releases/latest`、`https://crates.io/api/v1/crates/sea-orm` | 2.0.4（2026-09-27 发布），10,056 stars，33,070,032 下载，pushed 2026-12-28 | 现有 ORM 活跃、生产采用广，事务能力已够用 | §6：继续复用 SeaORM 2，不引入第二套 ORM |
| 2026-12-29 | Unit of Work 模式权威定义 | `https://martinfowler.com/eaaCatalog/unitOfWork.html`（HTTP 200，2002） | Fowler, PoEAA | 维护受事务影响的对象集合，协调写入与并发，避免每次变更都直写数据库；事务边界由 UoW 统一提交/回滚 | §5：`UnitOfWork` 端口形状（`repositories()` + `commit/rollback`） |
| 2026-12-29 | Event Sourcing 模式 | `https://martinfowler.com/eaaDev/EventSourcing.html`（HTTP 200） | Fowler | 以只追加事件序列作为事实源，当前状态由重放派生；读模型（projection）可随时重建 | §5：事件为事实源、投影可重建、`rebuild_*` 一致性校验 |
| 2026-12-29 | 事务恢复理论 | `https://api.crossref.org/works/10.1145/289.291` | Haerder & Reuter，ACM Computing Surveys，1983，DOI 10.1145/289.291 | ACID 与事务恢复：原子性要求跨表写要么全提交要么全回滚；恢复依赖日志与幂等重放 | §5：同事务原子组、回滚路径、投影重放幂等 |
| 2026-12-29 | 长事务与补偿 | `https://api.crossref.org/works/10.1145/38713.38742` | Garcia-Molina & Salem，SIGMOD 1987，DOI 10.1145/38713.38742 | 长事务拆分为可补偿子事务；跨系统一致性依靠补偿/幂等而非分布式锁 | §5：只保证本地 SQLite 事务原子性；Outbox 投递仍 at-least-once |
| 2026-12-29 | AgentScope 论文元数据 | `https://export.arxiv.org/api/query?id_list=2402.14034` | arXiv:2402.14034，2024-02-21 | 多 Agent 平台的可扩展消息/工具/记忆分层 | §5：消息/状态分层与持久化边界 |
| 2026-12-29 | CoALA 认知架构 | `https://export.arxiv.org/api/query?id_list=2309.02427` | arXiv:2309.02427，2023-09-05 | 语言 Agent 的模块化记忆（工作记忆/情景记忆/语义记忆）与决策循环 | §5：会话事件日志 = 情景记忆事实源，摘要投影 = 可查询工作视图 |
| 2026-12-29 | Rust 事件溯源/UnitOfWork 候选 crate | `https://crates.io/api/v1/crates/{cqrs-es,es-entity,eventual,eventstore,uow}`、`https://api.github.com/repos/{serverlesstechnology/cqrs,GaloyMoney/es-entity}` | `cqrs-es 0.5.0`（Apache-2.0，197,020 下载，507 stars）；`es-entity 0.24.6`（Apache-2.0，133,178 下载，25 stars）；`eventual 0.1.7`（2016 年后停更）；`eventstore 4.0.0`（外部 EventStoreDB 客户端）；`uow 0.0.3`（25 下载） | 均不匹配：`cqrs-es` 需另一套事件仓储抽象与 CQRS 聚合模型；`es-entity` README 明确仅支持 PostgreSQL + sqlx 编译期校验；`eventual` 停更；`eventstore` 依赖外部服务器；`uow` 不成熟 | §6/§7：不引入框架，按既有 SeaORM DDD 端口实现轻量适配 |
| 2026-12-29 | `async-trait`（SeaORM 公开 trait 实现需要） | `https://crates.io/api/v1/crates/async-trait`；`Cargo.lock` | 0.1.92（已在依赖树中，SeaORM 直接依赖） | 实现 `ConnectionTrait`/`TransactionTrait`（`#[async_trait]` 声明）需同款属性宏；版本已在锁文件，新增直接依赖不扩大供应链 | §6：workspace 固定 `=0.1.92` |
| 2026-12-29 | 外部框架最新提交核对 | `git ls-remote <repo> HEAD` | AgentScope `9c6e132513d6`、LangGraph `5069018864d5`、OpenAI Agents SDK `dd0cc4e44a21`、PydanticAI `8fef6b98b62d`、Mastra `d4e5ca952191`、Microsoft Agent Framework `0a4e3ab5584a` | 与下文 §4 对比快照一致 | §4 外部框架对比 |
| 2026-12-29 | AgentScope 投影实现 | `https://raw.githubusercontent.com/agentscope-ai/agentscope/9c6e132513d6/src/agentscope/app/_service/_session_projection.py`、`.../storage/_sql/_session_list.py`、`.../storage/_sql/_storage.py` | 9c6e132513d6 | ① `SessionProjection` 把 UI 卡片持久投影到目标会话，读时对账修复；② 会话列表投影在 SQL 中裁剪重字段（context/summary/tool_context）并派生状态标志；③ 存储写用 `INSERT ... ON CONFLICT DO UPDATE` 原子 upsert | §4/§7：读模型裁剪 + 原子 upsert + 乐观/整体写入 |
| 2026-12-29 | OpenAI Agents SDK 会话存储 | `https://raw.githubusercontent.com/openai/openai-agents-python/dd0cc4e44a21/src/agents/memory/sqlite_session.py`、`.../memory/session.py` | dd0cc4e44a21 | `SQLiteSession` 以 `agent_sessions`/`agent_messages` 两表保存会话条目；`SessionABC` 定义 `get_items/add_items/pop_item/clear_session`；无事件日志/投影，压缩用 bounded logical history + atomic suffix replacement | §4：会话存储 vs 事件投影差异；借鉴「后缀原子替换」思路 |
| 2026-12-29 | LangGraph 持久化 | `https://docs.langchain.com/oss/python/langgraph/persistence`（HTTP 200）；`.../langgraph/5069018864d5/libs/checkpoint-sqlite/langgraph/checkpoint/sqlite/__init__.py` | 5069018864d5 | Checkpointer 按 `thread_id`/`checkpoint_id` 保存每步图状态，SQLite saver 用事务提交写操作；Store 负责跨线程长期记忆；不是事件折叠投影 | §4：检查点 vs 事件投影；借鉴「按游标保存检查点」 |
| 2026-12-29 | PydanticAI 持久化 | `https://ai.pydantic.dev/durable_execution/overview/`、`https://ai.pydantic.dev/message-history/`（HTTP 200） | 8fef6b98b62d | Durable Execution 委托 Temporal/DBOS/Prefect/Restate/Hatchet 等引擎 journal 记录模型/工具调用并重放；`message_history` 由调用方持久化传入；无内建投影 | §4：重放语义 vs 本地 SQLite 事务；不引入外部 durable 引擎 |
| 2026-12-29 | Mastra 存储 | `https://mastra.ai/docs/storage/overview`（HTTP 200） | d4e5ca952191 | 存储按 domain 划分（memory/observability/workflows…），memory 域要求事务型数据库（libSQL/Postgres/Mongo）；无事件溯源投影 | §4：域划分与事务型后端选择 |
| 2026-12-29 | LlamaIndex / Haystack | `https://developers.llamaindex.ai/python/framework/module_guides/storing/chat_stores/`、`https://docs.haystack.deepset.com/docs/document-store`（HTTP 200） | 最新文档 | LlamaIndex `ChatStore` 为按 user/session key 的 KV 消息存储；Haystack 只有 DocumentStore；均无跨表事务与事件投影 | §4：排除理由 |

## 4. 外部 Agent 框架对比

候选池按 `AGENTS.md`：rig-core、AgentScope、LangGraph、AutoGen/Microsoft Agent Framework、Semantic Kernel、OpenAI Agents SDK、PydanticAI、Mastra、CrewAI、LlamaIndex、Haystack；所有候选权重相同。

| 框架/项目 | 版本/提交 | 持久化/事务/投影机制 | 依赖/组件 | 优势 | 代价/风险 | 对 OpenCreative 适配性 |
|---|---|---|---|---|---|---|
| AgentScope | `9c6e132513d6` | SQLAlchemy 2 异步存储（原生 upsert）；会话列表为 SQL 级裁剪投影；`SessionProjection` 把 UI 卡片持久投影到目标会话并在读取时对账修复；无事件折叠读模型 | Python；SQLAlchemy/Alembic/Redis | 投影与对账、原子 upsert、读模型裁剪重字段 | 非事件溯源；无 `UnitOfWork` | **借鉴**：读模型只保留摘要字段、原子 upsert、版本化/可对账；**不采用**：Redis/多方言存储 |
| rig-core | 本地 `96958b725c2c`（上游最新 `9c6b251045f5`） | `rig-ecs` 会话日志：变更先入会话 outbox，内核保存时只追加记录，`restore` 重放；`rig-sqlite` 用显式 SQLite 事务包多语句写；无投影/UnitOfWork 端口 | Rust/SQLite | 会话日志与恢复语义清晰，Rust 原生 | 无跨仓储事务抽象与事件投影 | **借鉴**：只追加日志 + 恢复；**不采用**：其 ECS/日志类型 |
| LangGraph | `5069018864d5` | Checkpointer 按线程保存每步状态检查点（SQLite saver 事务提交），Store 做长期记忆；可 time-travel/interrupt 恢复；无事件投影 | Python/JS；SQLite/Postgres | 检查点/恢复成熟 | 图状态模型与本项目单循环不同；无事件事件源投影 | **不采用**：仅借鉴「检查点 + 游标」概念 |
| PydanticAI | `8fef6b98b62d` | Durable Execution 委托外部引擎（Temporal/DBOS 等）journal 记录并重放模型/工具调用；消息历史由调用方传入；无内建事件投影 | Python；多 durable 引擎可选 | 重放/幂等语义强 | 外部引擎重；无本地 SQLite 事务/投影 | **不采用**：需要 SQLite 本地闭包 |
| OpenAI Agents SDK | `dd0cc4e44a21` | `SQLiteSession`（`agent_sessions`/`agent_messages`）保存会话条目；`SessionABC` 抽象存储；压缩用原子后缀替换；无事件日志/投影 | Python | 会话存储接口简洁；后缀替换原子性 | 无跨表事务、无投影重建 | **借鉴**：存储端口化、原子后缀替换；**不采用**：消息表即事实源 |
| Mastra | `d4e5ca952191` | 存储按 domain 划分，memory 域要求事务型数据库；无事件折叠投影/UnitOfWork | TypeScript | 域划分清晰 | 无事件投影/跨仓储事务抽象 | **不采用** |
| Microsoft Agent Framework | `0a4e3ab5584a` | 会话/工作流托管状态与 checkpoint；无本地 SQLite 事件投影模型 | .NET/Python | 工作流检查点完整 | 架构不匹配本地单写者 SQLite | **不采用** |
| Semantic Kernel / CrewAI / LlamaIndex / Haystack | 最新 HEAD 同前 | 记忆/聊天存储/文档存储为主；无事件日志折叠投影与跨仓储 `UnitOfWork` | .NET/Python | 各自领域成熟 | 与本地事件投影 + 事务边界诉求不匹配 | **排除**（记录理由） |

## 5. 理论基础、论文与标准映射

| 论文/标准/报告 | 作者/机构/年份 | 核心结论 | 落地映射 | 不适用边界 |
|---|---|---|---|---|
| Unit of Work（PoEAA 模式条目） | Martin Fowler，2002 | 以事务单元集中跟踪并提交一组对象变更，协调并发与原子性 | `UnitOfWork` 端口：`repositories()` 暴露事务作用域仓储，`commit/rollback` 统一结束；driver 跨仓储写入组迁移到 `with_unit_of_work` | 模式面向 ORM 对象跟踪；本项目以「事务作用域仓储句柄」实现，不做对象 identity map |
| Event Sourcing（模式条目） | Martin Fowler | 以只追加事件序列为事实源，当前状态由重放得到，读模型可随时重建 | 事件表为事实源；`SessionSummary` 由事件确定性折叠；`rebuild_session/rebuild_all` 与增量折叠结果必须一致 | 本项目不是全量事件溯源：消息/快照/配置仍是关系表；只有选定读模型走投影 |
| Principles of transaction-oriented database recovery（DOI 10.1145/289.291） | Haerder & Reuter，ACM Computing Surveys，1983 | 事务原子性/持久性/恢复依赖日志与幂等重放；未提交写不可见 | 所有跨表写同事务；`UnitOfWork` 失败回滚；投影重放幂等；`last_event_seq` 不超前 | 论文面向 WAL/恢复算法；本项目复用 SQLite WAL，不自行实现恢复协议 |
| Sagas（DOI 10.1145/38713.38742） | Garcia-Molina & Salem，SIGMOD，1987 | 长事务拆为可补偿子事务，异步外部效果需要补偿/幂等 | 本地事务只覆盖 SQLite 写入；Outbox 投递保持 at-least-once + 幂等处理器，不试图把模型/工具调用纳入事务 | 单进程单库不需要 saga 编排日志 |
| AgentScope（arXiv:2402.14034） | Gao 等，2024 | 多 Agent 平台需清晰的消息、记忆、工具分层 | 会话事件、投影读模型、仓储端口分层；`Projection` 作为独立端口而非塞进事件仓储 | 分布式/多租户运行时不在本批范围 |
| CoALA（arXiv:2309.02427） | Sumers 等，2023 | 语言 Agent 的模块化认知架构：工作记忆/情景记忆/语义记忆与决策循环分离 | 事件日志作为情景记忆事实源，`SessionSummary` 是可查询工作视图，可由日志重建 | 论文为认知架构框架，不规定存储实现 |
| DeepSeek Harness `session-projection` / `session-projection-cache` 文档（工程参考） | DeepSeek，2026 | 投影注册表按 `stateVersion` 失效检查点；`asOfSeq` 标注折叠水位；日志权威、缓存落后可自愈；同步 fold 对无关事件零工作 | `session_summaries.schema_version` + `last_event_seq`；版本不匹配或缺失时同事务重放重建；`apply_event` 纯函数、无关事件只推进水位 | 不采用其 Cordis 插件注册与 JSON 文件缓存 |

## 6. 候选开源组件成熟度矩阵

| 候选 | 版本 | 许可证 | stars/下载量/生产采用 | 最近 release/commit | 维护与安全 | 功能/协议覆盖 | 测试/文档 | 适配性 | 结论 |
|---|---|---|---|---|---|---|---|---|---|
| 现有 SeaORM 2 + SQLite 连接池 | 2.0.4 | MIT OR Apache-2.0 | 10,056 stars；33,070,032 下载；本项目唯一持久化栈 | 2026-09-27 发布，pushed 2026-12-28 | 活跃；`forbid(unsafe_code)` 生态 | `DatabaseTransaction` 可共享、嵌套 `begin` = SAVEPOINT、`ConnectionTrait`/`TransactionTrait` 完整 | `sqlite_tests` 等完善 | 与现有 DDD 仓储零摩擦，仅需统一连接句柄 | **复用并扩展（方案 A）** |
| `async-trait` | 0.1.92 | MIT OR Apache-2.0 | 已在 `Cargo.lock`（SeaORM 直接依赖） | 锁文件现有版本 | 极成熟；新增直接依赖不改变依赖图 | 实现 `ConnectionTrait`/`TransactionTrait` 所需属性宏 | 宏 crate，广泛使用 | 完全匹配 | **提升为直接依赖（版本固定）** |
| `sqlx` | 0.9.1 | MIT OR Apache-2.0 | 232,400,433 下载 | 2026-11-18 | 活跃 | SQLite 事务/连接池 | 完善 | 已被 SeaORM 封装；直接用会绕开 DDD 实体/Mapper，违反规则第 7 节 | **不直接引入**（经 SeaORM 使用） |
| `cqrs-es` | 0.5.0 | Apache-2.0 | 507 stars；197,020 下载 | 2025-12-30 | 活跃 | 聚合/事件/查询仓储的 CQRS 框架，自带事件存储抽象 | 一般 | 需把现有 SeaORM 聚合改写为 CQRS 聚合、另起事件存储；与 SeaORM DDD 规则冲突 | **不采用** |
| `es-entity` | 0.24.6 | Apache-2.0 | 25 stars；133,178 下载 | 2026-12-28 | 活跃（GaloyMoney） | 事件溯源实体框架；README 明确「simplifies building event-sourced applications with PostgreSQL」、sqlx 编译期校验 | 有 Book | 仅 PostgreSQL，不支持 SQLite；派生宏模型与现有实体不兼容 | **不采用** |
| `eventual` | 0.1.7 | MIT | 123,459 下载 | 2016-05 | 停更 | 旧式 future/事件循环工具 | 无维护 | 不满足维护与功能要求 | **不采用** |
| `eventstore` | 4.0.0 | Apache-2.0 | 176,321 下载 | 2025-02 | 维护中 | EventStoreDB 客户端，依赖外部服务器 | 官方文档 | 本项目本地嵌入式 SQLite，无外部事件库 | **不采用** |
| `uow` | 0.0.3 | MIT OR Apache-2.0 | 25 下载 | 2026-12-14 | 极早期 | 未在生产验证 | 无 | 不成熟 | **不采用** |

## 7. 方案对比与推荐

### 7.1 备选方案

1. **方案 A（推荐）：SeaORM 事务作用域仓储 + 同步事务投影 + 检查点/重建 + `session.summary` RPC**
   - `domain::repositories` 新增 `UnitOfWork`/`UnitOfWorkFactory`/`CommitReceipt`/`with_unit_of_work`、`Projection`、`SessionSummaryRepository`；`Repositories` 增加 `unit_of_work` 与 `session_summaries`。
   - 持久化层新增 `connection.rs`（`SqliteConn` 枚举实现 `ConnectionTrait`/`TransactionTrait`，事务模式 `begin()` = SAVEPOINT）、`unit_of_work.rs`（`SqliteUnitOfWorkFactory`/`SqliteUnitOfWork`，事务内禁用嵌套 UoW）、`projections/session_summary.rs`（实现 `Projection`），全部 `Sqlite*Repository` 改为持有 `SqliteConn`。
   - `append_event_in_connection` 在事件写入同事务内折叠 `session_summaries`，版本不匹配或行缺失时按事件日志重建；`rebuild_session/rebuild_all` 分页重放。
   - AgentLoop 的 5 组跨仓储写入迁移到 `with_unit_of_work`；新增 `session.summary` RPC 与 `SessionSummary` DTO；`PROTOCOL_VERSION` → `2026-12-29.2`。
   - 代价：触及全部仓储构造（机械替换）与 4 个 driver 文件；新增 `async-trait` 直接依赖（已是传递依赖）；基线新增 `session_summaries` 表；协议破坏性提升版本并重生成 schema。
   - 收益：设计 08 的 UoW/Projection 缺口闭环；跨表写入原子、可组合；会话摘要可查询、可重建、可版本失效；不引入新存储栈。
2. **方案 B：引入 `cqrs-es`/`es-entity` 事件溯源框架重写聚合**
   - 用成熟 ES 框架自带事件存储/投影器。
   - 代价：PostgreSQL 限定或第二套事件仓储；现有 SeaORM 实体/仓储/测试大面积重写；违反「不引入两套持久化栈」与单基线 SQLite 决策。
   - 收益：框架化事件溯源；对当前本地 SQLite DDD 架构不划算。
3. **方案 C：只做 `SessionSummary` 投影，不实现 `UnitOfWork`**
   - 投影写入仍走各仓储自管事务，跨仓储写入组维持多次提交。
   - 代价：不满足设计 08「所有跨表修改在同一事务」与路线图 H5 出口；崩溃窗口仍可能留下消息已写而事件未写。
   - 收益：改动小；但属于残缺实现。

### 7.2 推荐方案

- 推荐 **方案 A**：复用 SeaORM 现有事务能力与 DDD 仓储，最小新增抽象解决「跨仓储事务」与「可重建投影」，并把能力接入 AgentLoop 与 RPC 使其真实生效。
- 默认边界：SQLite 单写者、无嵌套 UoW（事务内再 `begin` 返回 `StoreError::NestedUnitOfWork` 而不是死锁）；投影折叠纯函数、同序号幂等、缺号报 `ProjectionSequence` 由调用方/写路径重建；检查点版本常量 `SESSION_SUMMARY_SCHEMA_VERSION = 1`。
- 放弃 B 的原因：SQLite 本地闭包与现有 SeaORM DDD 是已接受 ADR-0003 决策；ES 框架不兼容或引入第二套存储。
- 放弃 C 的原因：不满足 UoW 验收项，跨表原子性仍缺失。
- 自研边界：仅实现领域端口、事务/连接句柄适配与纯折叠函数；事务、SAVEPOINT、连接池、ORM、SQL 执行全部复用 SeaORM 2/sqlx；不重写任何数据库基础设施。

## 8. 用户确认

- 确认方式：2026-12-29 拟用选项式 `message_user__request_user_input` 提交 Q1（方案 A/B/C）、Q2（投影检查点版本失效：自动重建 / 报错要求手工修复 / 忽略）、Q3（是否暴露 `session.summary` RPC：暴露 / 仅内部 API）。
- 工具返回：`request_user_input is unavailable in Default mode`。
- 处理：按 `AGENTS.md` 第 9 节第 8 条记录无法询问原因，采用推荐项——方案 A；检查点版本不匹配时自动同事务重建；新增 `session.summary` RPC（`SessionIdParams` → `SessionSummaryResult`）。
- 关联 ADR：`docs/adr/0018-unit-of-work-and-projection.md`（用户已于 2026-12-29 验收通过，状态：已接受）。

## 9. 实现边界、风险与不采纳项

- 目标模块：
  - 领域：`domain/projection/{mod,session_summary}.rs`（`SessionSummaryRecord`、`ProjectionRebuildReport`、`apply_event`/`initial_summary`/`SESSION_SUMMARY_SCHEMA_VERSION`）；`domain/repositories/unit_of_work.rs`（`UnitOfWork`、`UnitOfWorkFactory`、`CommitReceipt`、`with_unit_of_work`）；`domain/repositories/projection.rs`（`Projection`、`SessionSummaryRepository`）；`domain/repositories/mod.rs` 导出与 `Repositories` 新字段；`domain/error.rs` 新增 `TransactionClosed`/`NestedUnitOfWork`/`ProjectionSequence`。
  - 持久化：`connection.rs`（`SqliteConn`/`TransactionHandle`）、`unit_of_work.rs`、`projections/{mod,session_summary}.rs`、`repositories/session_summary/{mod,store}.rs`、全部仓储构造改为 `SqliteConn`、`database.rs` 装配 `build_repositories(conn, factory)`、`helpers.rs` 事件写入同事务折叠投影、`migrations/baseline/projection.rs`、`entities/session_summary.rs`、`mappers/session_summary.rs`。
  - 协议/服务：`oc-protocol` 新增 `SessionSummary`/`SessionSummaryResult`/`methods::SESSION_SUMMARY`，`PROTOCOL_VERSION` → `2026-12-29.2`，`schema.rs` 注册并重生成产物；`CoreService` 新增 `session_summary`/`rebuild_session_summary`/`rebuild_all_session_summaries`/`projection()`；`rpc/handlers/session.rs` 新增 `handle_session_summary`；`Repositories` 新增 `session_summary_projection: Arc<dyn Projection>`（由 `build_repositories` 装配）；`rpc/service.rs` 的 `handle`/`dispatch`/`require_controller` 拆到 `rpc/dispatch.rs`。
  - Driver：`StateMachineAgentLoop` 增加 `unit_of_work: Arc<dyn UnitOfWorkFactory>`；`turn_lifecycle.rs`（`start_turn`/`finish_cancelled`/`finish_failed`）、`model_step.rs`（`finish_text_response`）、`loop_runner.rs`（`complete_turn`）、`recovery_step.rs`（`persist_partial_response`）、`tool_step.rs`（`apply_tool_result`）改用 `with_unit_of_work`。
  - 测试：`src/testing/projection.rs`（纯折叠/幂等/缺号/版本/计数）；`tests/unit_of_work.rs`（原子提交、失败回滚、事务内仓储句柄、嵌套拒绝、事务结束后拒绝写入、AgentLoop 崩溃语义）；`tests/projection.rs`（事件同事务更新、重建一致、版本失效自愈、分页重放、`session.summary` RPC、IPC 端到端）。
- 失败/取消/恢复/并发/安全语义：
  1. 提交：`with_unit_of_work` 闭包 `Ok` → `commit`；`Err` → `rollback` 并透传原错误；显式 `rollback()` 幂等消费。
  2. 事务结束：`commit/rollback` 后句柄 `Option` 置空；残留事务作用域仓储写入返回 `DbErr::Custom` → `StoreError::Database`（不落池连接）。
  3. 嵌套：事务作用域 `Repositories.unit_of_work.begin()` 返回 `StoreError::NestedUnitOfWork`，避免单连接池自锁。
  4. 投影：`apply_event` 对 `seq <= last_event_seq` 幂等忽略；对 `seq > last + 1` 返回 `ProjectionSequence`；写路径捕获缺号后按日志重建；`schema_version` 不匹配行视为过期并重建。
  5. 并发：单连接池 + 单写者；`SqliteConn` 事务模式通过 `tokio::sync::Mutex` 串行访问外部事务；不跨 `.await` 持 `std::sync::Mutex`。
  6. 安全：不新增网络/子进程/凭据面；投影仅存计数、标题、cwd 与 ID，不存消息正文/工具输出/审批摘要，不含密钥。
- 不采纳项：方案 B/C；`cqrs-es`/`es-entity`/`eventstore`；工具结果与 `ToolCallCompleted` 的同事务（需改 `ToolExecutor` 契约，见后续）；快照/事件裁剪；迁移升级矩阵与备份导出。

## 10. 验收与回归计划

- 验收标准：
  1. `UnitOfWork`：事务内多仓储写入提交后全部可见，失败自动回滚后全部不可见；`rollback` 后不可见；嵌套 `begin` 返回错误；`commit` 后事务作用域仓储写入失败且不影响池数据。
  2. 事件写入与投影：`SessionCreated`/`TurnStarted`/`AssistantMessage`/`ToolCallStarted`/`ToolCallCompleted`/`Approval*`/`ContextCompacted`/`RecoveryAttempted`/`Subagent*`/`Controller*` 增量折叠正确；事件与投影同事务（投影失败/事件失败任一都不留半态）。
  3. 重建：`rebuild_session` 与增量结果逐字段相等；删除/篡改摘要行后重建恢复；`schema_version` 不匹配行在写路径或读取路径自愈；`rebuild_all` 计数正确；分页重放（> 页大小）与单页一致。
  4. AgentLoop 装配：完成一轮真实 turn 后摘要 turn/message/tool 计数正确；`turn.start` 消息与 `TurnStarted`/快照同事务。
  5. RPC：`session.summary` 返回投影（含 `last_event_seq`、计数）；未知会话返回 `NOT_FOUND`；schema 生成物同步；`PROTOCOL_VERSION` 更新。
  6. 回归：内置工具 47、配置总数 127 不变；全部既有测试通过；`cargo xtask check` 通过；生产文件 ≤400 行、测试 ≤500 行、函数 ≤50 行。
- 测试层级与失败路径：
  - 白盒 `src/testing/projection.rs`：fold、幂等、缺号、版本常量、报告累加。
  - 集成 `tests/unit_of_work.rs`：提交/回滚/嵌套/失效句柄/池不可见。
  - 集成 `tests/projection.rs`：事件驱动投影、重建一致、版本失效、分页、RPC 与 IPC。
  - 既有 `persistence_ddd`/driver 测试回归。
- 可观测指标与回滚：无新增配置；`session_summaries` 为派生数据，删除即可触发重建；协议破坏性提升版本，旧客户端在 `initialize` 被拒绝。

## 11. 实施结果与门禁（2026-12-29）

- 已按方案 A 落地：
  1. 领域端口：`domain::repositories::{UnitOfWork, UnitOfWorkFactory, CommitReceipt, with_unit_of_work, Projection, SessionSummaryRepository}`；`Repositories` 拆到 `domain/repositories/registry.rs` 并新增 `unit_of_work`/`session_summaries`/`session_summary_projection`；`StoreError` 新增 `TransactionClosed`/`NestedUnitOfWork`/`ProjectionSequence`。
  2. 纯投影：`domain/projection/session_summary.rs` 提供 `SessionSummaryRecord`、`ProjectionRebuildReport`、`initial_summary`、`apply_event`（覆盖 17 种 `EventKind`，同序号幂等、跳号报 `ProjectionSequence`）；`constants::event_status::OK` 成为工具成功状态唯一来源（`tool_executor::constants::STATUS_OK` 引用它）。
  3. SQLite 适配：`connection.rs`（`SqliteConn`/`TransactionHandle` 实现 `ConnectionTrait` 与 `TransactionTrait`，事务模式 `begin()` 为 SAVEPOINT）、`unit_of_work.rs`（`SqliteUnitOfWorkFactory`/`SqliteUnitOfWork`/`NoNestedUnitOfWork`）、全部 `Sqlite*Repository`（含 memory/config/task 子模块）改用 `SqliteConn`、`database.rs` 统一 `build_repositories(conn, factory)`。
  4. 事件同事务投影：`helpers::append_event_in_connection` 插入事件后调用 `session_summary::store::apply_event_in_connection`（缺号/缺行/版本过期自动重建，新增 `apply_strict_in_connection` 供 `Projection::apply` 暴露缺号错误）；`session_summaries` 表进入单一 baseline（`baseline/projection.rs`，含 FTS 无关的 `idx_session_summaries_updated` 与级联外键）；`SqliteSessionSummaryProjection` 实现 `Projection`（`apply`/`rebuild_session` 分页重放/`rebuild_all`）。
  5. AgentLoop 接入：`StateMachineAgentLoop.unit_of_work`；`start_turn`（用户消息 + `TurnStarted` + 快照，抽 `submit_user_prompt`/`persist_turn_start` 控制函数长度）、`finish_text_response`（助手消息 + `AssistantMessage` + 快照）、`persist_partial_response`（部分输出 + 事件）、`complete_turn`/`finish_cancelled`/`finish_failed`（终态事件 + 快照）、`apply_tool_result`（工具消息 + 快照，抽 `note_tool_outcome`/`persist_tool_result`/`finish_tool_outcome`）。
  6. 协议/RPC：`SessionSummary`/`SessionSummaryResult` DTO 与 `session.summary` 方法；`PROTOCOL_VERSION = 2026-12-29.2`；`cargo xtask schema` 重生成 `packages/protocol/schema/protocol.schema.json`；`CoreService::session_summary` 在检查点缺失/版本过期时重建后再返回；未知会话返回 `NOT_FOUND`。
  7. 依赖：新增 workspace 固定 `async-trait = "=0.1.92"`（SeaORM 已依赖同版本，仅提升为 `oc-core` 直接依赖）；无新增配置键（配置总数 127）、无新增工具（内置工具 47）。
- 测试与门禁结果：
  - 白盒 `testing::projection` 5 项（全事件类型折叠、幂等、缺号、重建报告、子代理父会话）。
  - 集成 `tests/unit_of_work.rs` 5 项（跨仓储提交、失败回滚、显式回滚/提交回执、嵌套拒绝不死锁、事务结束后仓储拒绝写入且池仍可用）。
  - 集成 `tests/projection.rs` 8 项（仓储写事件折叠、重建修复删除/损坏检查点、旧版本检查点事件写路径与读取路径自愈、`rebuild_all` 计数、`Projection::apply` 幂等与缺号、`session.summary` RPC 与 `NOT_FOUND`、AgentLoop 完整 turn 摘要与重建一致、失败回滚）。
  - `cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`（含 `oc-sandbox-native` 与 `cargo doc --workspace --no-deps`）全部通过。
  - 规模检查：本轮新增/修改生产 `.rs` 全部 ≤400 行、测试 `.rs` ≤500 行、新增/修改函数 ≤50 行（`rpc/service.rs` 由 418 行拆出 `dispatch.rs` 后降至 376 行）。
- 已知未覆盖（留后续）：工具结果消息与 `ToolCallCompleted` 事件仍分两次写入（需调整 `ToolExecutor` 契约）；`recover_incomplete` 启动恢复仍先写事件再写快照；快照/事件裁剪、迁移升级矩阵与备份导出；`CostView`/`SearchIndex` 等后续投影复用同一端口。
