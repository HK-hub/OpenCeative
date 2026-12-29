# ADR-0018：H5 UnitOfWork 跨仓储事务与 SessionSummary 事件投影

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队（选项工具在 Default 模式不可用，已按规则记录并采用推荐方案）
- 取代：无（补全 ADR-0003 SeaORM DDD 持久化与设计 08 的 UnitOfWork/Projection 缺口）

## 背景

设计 08 要求「所有跨表修改在同一事务」「Outbox/EventStore/RunSnapshot/Compaction 由 UnitOfWork 统一提交」「Projection 可从事件日志重建」，但当前实现中：

1. 每个 `Sqlite*Repository` 各自持有 `DatabaseConnection` 并在方法内自行 `begin()/commit()`，应用层没有可组合的事务边界；AgentLoop 的「用户消息 + `TurnStarted` + 快照」「助手消息 + `AssistantMessage` + 快照」「终态事件 + 快照」分别落在多个独立事务中，中途失败会留下半提交状态。
2. 没有事件投影与读模型：客户端只能拉取全量事件自行重放才能获得会话统计；设计 08 的 `Projection` 端口、`SessionSummary` 读模型与重建流程均未落地。

参考项目证据（详见 `docs/research/20261229-unit-of-work-projection.md`）：

- OpenCode `packages/core/src/bus.ts`：注册在事件提交内的 projector 与事件行、序号表同事务写入；`session/projector.ts` 把 usage/time 增量折叠回会话行。
- DeepSeek Harness `session-projection` / `session-projection-cache`：`stateVersion` 失效检查点、`asOfSeq` 水位、日志权威缓存可自愈。
- MiniMax Code `message search-index`：写观察者在消息写事务内同步索引，另提供游标分批回填。
- Codex `state/runtime/backfill.rs`：从 rollout 日志按水位回填 `threads` 查询读模型。
- Pi `durable/docs/spec.md`：Session 原子提交多条记录，只有已提交状态可观察，提交持久化后按序发布。
- Crush `internal/session/session.go`：`WithTx(tx)` 事务作用域查询对象 + 提交后发布。

## 备选方案

| 方案 | 说明 | 取舍 |
|---|---|---|
| A（推荐） | 在现有 SeaORM DDD 仓储之上引入 `UnitOfWork` 端口与「事务作用域仓储集合」；`SqliteConn` 统一连接池/外部事务；事件写入同事务折叠 `SessionSummary` 投影；新增 `session.summary` RPC | 零新存储栈、与既有仓储/测试兼容；需机械替换全部仓储构造并触及 driver 写入组；新增 `async-trait` 直接依赖（已是传递依赖） |
| B | 引入 `cqrs-es` / `es-entity` 等事件溯源框架重写聚合与存储 | `es-entity` 仅 PostgreSQL；`cqrs-es` 需要第二套事件仓储与 CQRS 聚合模型，与 ADR-0003 冲突 |
| C | 只实现 `SessionSummary` 投影，不做 `UnitOfWork` | 无法保证跨仓储写入原子性，不满足设计 08 与 H5 出口 |

## 决策

采用方案 A：

1. **端口（`domain::repositories`）**：
   - `UnitOfWork`（`repositories() -> &Repositories`、`commit(self: Box<Self>) -> RepoFuture<CommitReceipt>`、`rollback(self: Box<Self>)`）、`UnitOfWorkFactory`（`begin()`）、`CommitReceipt { committed_at_ms }` 与辅助函数 `with_unit_of_work(factory, async |repos| ...)`（`Ok` 提交、`Err` 回滚并透传）。
   - `Projection`（`name()`、`schema_version()`、`apply(&Event)`、`rebuild_session`、`rebuild_all`）与 `SessionSummaryRepository`（`get`/`list`/`save`/`delete`，返回 `SessionSummaryRecord { schema_version, summary }`）。
   - `Repositories` 新增 `unit_of_work: Arc<dyn UnitOfWorkFactory>`、`session_summaries: Arc<dyn SessionSummaryRepository>`。
   - `StoreError` 新增 `TransactionClosed`、`NestedUnitOfWork`、`ProjectionSequence { expected, found }`。
2. **SQLite 适配器（`infrastructure::persistence`）**：
   - `connection.rs`：`SqliteConn = Pool(DatabaseConnection) | Transaction(Arc<TransactionHandle>)`，实现 `ConnectionTrait` 与 `TransactionTrait`；事务模式 `begin()` 调用 `DatabaseTransaction::begin()` 生成 SAVEPOINT，因此既有仓储方法无需改写内部 `begin()/commit()`。
   - `unit_of_work.rs`：`SqliteUnitOfWorkFactory::begin()` 开启顶层事务并构建事务作用域 `Repositories`；`SqliteUnitOfWork::commit/rollback` 取走并结束顶层事务；事务作用域 `Repositories.unit_of_work` 返回 `NestedUnitOfWork` 错误（避免单连接池自锁）；提交/回滚后对残留仓储的访问返回 `TransactionClosed` 对应数据库错误。
   - 全部 `Sqlite*Repository`（含 memory / config 子模块）字段与构造器改为 `SqliteConn`；`database.rs` 的 `build_repositories(conn, factory)` 统一装配。
3. **事件写入同事务维护投影**：
   - 唯一事件写入咽喉 `helpers::append_event_in_connection` 在插入事件行后调用 `session_summary::store::apply_event_in_connection`；所有既有写入路径（会话创建、controller、压缩、driver、工具执行器、子代理）自动生效。
   - 存在当前版本检查点时：`Event.seq <= last_event_seq` 幂等忽略，连续序号增量折叠，跳号返回 `ProjectionSequence` 并触发按日志重建；行缺失或 `schema_version` 不一致时按会话全部事件（同连接可见）重放重建。
4. **领域投影（`domain::projection::session_summary`）**：
   - `SessionSummary` DTO 定义在 `oc-protocol`（RPC 与领域共用同一规范类型），`SessionSummaryRecord`、`ProjectionRebuildReport`、`SESSION_SUMMARY_SCHEMA_VERSION = 1`、`initial_summary`、`apply_event` 位于领域层，纯函数无 IO。
   - 计数覆盖：turns started/completed/failed/cancelled、assistant messages、tool calls started/completed/failed（完成状态非 `ok`）、approvals requested/resolved、compactions、recovery attempts、subagents started/completed、controller client/epoch、`last_event_seq`、`created_at_ms`/`updated_at_ms`。
5. **检查点表（单一 baseline 新增）**：
   - `session_summaries`：`session_id` PK、`schema_version`、标题/cwd/父会话、controller、`last_event_seq`、全部计数列、`created_at_ms`/`updated_at_ms`；索引 `idx_session_summaries_updated (updated_at_ms)`；外键 `session_id → sessions.id ON DELETE CASCADE`。
   - `SqliteSessionSummaryProjection` 实现 `Projection`：`apply` 复用 store；`rebuild_session` 分页重放事件并覆盖检查点；`rebuild_all` 遍历会话并汇总报告。
6. **装配与接入**：
   - `Repositories` 新增 `session_summary_projection: Arc<dyn Projection>`（由 `build_repositories` 装配）；`CoreService` 暴露 `session_summary(session_id)`（缺失/过期时重建）、`rebuild_session_summary`、`rebuild_all_session_summaries`、`projection()`；RPC 分发从 `rpc/service.rs` 拆到 `rpc/dispatch.rs` 以保持文件行数约束。
   - `StateMachineAgentLoop` 注入 `unit_of_work`，以下写入组改用 `with_unit_of_work`：`start_turn`（用户消息 + `TurnStarted` + 快照）、`finish_text_response`（助手消息 + `AssistantMessage` + 快照）、`persist_partial_response`（部分输出 + `AssistantMessage`）、`complete_turn`（`TurnCompleted` + 快照）、`finish_cancelled`（`TurnCancelled` + 快照）、`finish_failed`（`TurnFailed` + 快照）、`apply_tool_result`（工具结果消息 + 快照）。
7. **协议**：新增 `methods::SESSION_SUMMARY = "session.summary"`，参数 `SessionIdParams`，结果 `SessionSummaryResult { summary: SessionSummary }`；`PROTOCOL_VERSION` 提升为 `2026-12-29.2` 并重生成 JSON Schema/TS 类型。
8. **不变式**：SQLite 单写者与现有池配置不变；不引入嵌套 UoW；投影不存消息正文/工具输出/审批摘要；不改变事件种类与既有事件 payload；配置总数 127、内置工具 47 不变。

## 后果

- 收益：跨仓储写入可组合为单一事务，失败自动回滚；会话摘要读模型实时一致、可重建、可版本失效自愈；AgentLoop 与 RPC 真实使用；为后续 `CostView`/`SearchIndex` 投影与 Postgres 适配建立端口。
- 成本/约束：全部仓储构造签名破坏性变更（同步更新）；新增 `async-trait = "=0.1.92"` 直接依赖（SeaORM 已使用同版本）；`session_summaries` 为派生表，新增写入放大（每事件一次 upsert）；协议破坏性提升版本；`rebuild_all` 在会话量大时需分页。
- 已知未覆盖：工具结果消息与 `ToolCallCompleted` 事件仍由 `ToolExecutor` 先写事件、driver 后写消息，未合并为同一事务（需调整 `ToolExecutor` 契约，列入后续）；启动崩溃恢复 `recover_incomplete` 仍分别写事件与快照；快照/事件裁剪、迁移升级矩阵与备份导出未做。

## 验证

- 白盒：`src/testing/projection.rs`（fold/幂等/缺号/报告/版本）。
- 集成：`tests/unit_of_work.rs`（提交/回滚/嵌套拒绝/事务结束拒绝写入/池不可见）、`tests/projection.rs`（事件同事务折叠、重建一致、版本失效自愈、分页重放、`session.summary` RPC、IPC 端到端）、AgentLoop 集成断言摘要计数。
- 全量门禁：`cargo fmt --all`、`git diff --check`、`cargo clippy --workspace --all-targets --offline -- -D warnings`、`cargo test --workspace --offline --exclude oc-sandbox-native`、`cargo xtask schema --check`、`cargo xtask check`。
