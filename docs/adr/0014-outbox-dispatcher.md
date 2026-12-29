# ADR-0014：Outbox Dispatcher 与配置变更通知

- 状态：已接受（2026-12-29）
- 日期：2026-12-29
- 决策者：OpenCreative 团队 + 用户方向确认（方案 A；选项工具在 Default 模式不可用，已按规范记录并采用推荐项）
- 取代：无（补全 H5 持久化恢复中的 Outbox dispatcher，不改对外协议）

## 背景

现有 `outbox_events` 表在配置写入（`config.set`/`unset`）时与 `config_values`/`config_history` 同事务插入 `config.changed` 事件，但没有任何消费者：事件永久停留在 pending，`OutboxRepository` 只有 `list_pending`/`mark_dispatched` 两个方法且仅测试调用，没有重试、退避、死信、worker 生命周期或通知通道。`docs/design/harness/08-事件持久化与恢复.md` 要求“事务提交后由 dispatcher 投递，游标/重试/去重；推送失败不影响已提交状态”，`14-配置中心与执行环境.md` 要求 `ConfigChanged` Outbox 与缓存失效。调研见 `docs/research/20261229-outbox-dispatcher.md`：Meta muse `scheduler.delivery_outbox` 使用 `attempt_count/next_attempt_at_utc/last_error/delivered_at_utc` 状态模型；OpenCode 用 SQLite 持久 inbox + doorbell 状态机保证崩溃恢复；Pi durable spec 要求外部副作用不在变更事务内、持久化后再发布；Microservices.io Transactional Outbox 与 Sagas 论文给出 at-least-once + 幂等消费者边界。本项目复用现有 SQLite/SeaORM 事务、`tokio::sync::{broadcast,watch}`、`Clock` 与 `TelemetrySink`，不新增依赖。

## 备选方案

| 方案 | 内容 | 代价 | 结论 |
|---|---|---|---|
| A（推荐） | 扩展 `outbox_events` 状态列 + `OutboxHandler`/`OutboxDispatcher` 端口 + `DefaultOutboxDispatcher`（路由/重试退避/死信）+ `ConfigChangeNotifier` 广播 + CoreService/CLI worker + 6 条 `outbox.*` 配置 | 破坏性调整 `OutboxRepository` 方法与 baseline schema，需要更新既有测试 | **采用** |
| B | 引入 `apalis`/`apalis-sqlite` 作为通用任务队列 | 队列表与现有 SeaORM 配置事务分离，无法继续原子写 Outbox；引入新依赖与运行时 | 不采用 |
| C | 配置写入成功后直接进程内广播，不做持久 Outbox 重试 | 崩溃/失败丢失通知、无死信/游标，`outbox_events` 继续堆积，违背设计 08 | 不采用 |

## 决策

### 1. 领域模型与仓储

1. `OutboxEvent` 扩展字段：`attempts: u32`、`available_at_ms: u64`、`last_error: Option<String>`、`dispatched_at_ms: Option<u64>`、`dead_at_ms: Option<u64>`；新增 `harness::outbox::OUTBOX_TOPIC_CONFIG_CHANGED = "config.changed"` 公共常量，配置仓储写入引用该常量（不再在持久化层私自定义 topic 字符串）。
2. `OutboxRepository` 改为：
   - `list_due(now_ms, limit)`：仅返回 `dispatched_at_ms IS NULL AND dead_at_ms IS NULL AND available_at_ms <= now_ms`，按 `id ASC` 排序；
   - `get(id)`：读取事件完整状态；
   - `mark_dispatched(id, now_ms)`：写 `dispatched_at_ms`；
   - `mark_retry(id, attempts, available_at_ms, error)`：写尝试次数、下次可投递时间与截断错误摘要；
   - `mark_dead(id, attempts, dead_at_ms, error)`：写死信时间、尝试次数与错误摘要。
3. 单一 baseline `outbox_events` 新增列：`attempts INTEGER NOT NULL DEFAULT 0`、`available_at_ms BIGINT NOT NULL DEFAULT 0`、`last_error TEXT NULL`、`dead_at_ms BIGINT NULL`；`idx_outbox_events_pending` 调整为 `(dispatched_at_ms, dead_at_ms, available_at_ms, id)`。配置写入同事务插入时显式写默认值（attempts 0/available 0/last_error null/dead null）。
4. 配置写入路径保持 `config_values` + `config_history` + `outbox_events` 同事务不变。

### 2. Outbox 端口与分发算法

1. 新增 `harness/outbox/` 模块：
   - `OutboxHandler` 端口：`name()`、`handles(topic)`、`handle(event) -> OutboxFuture<Result<(), OutboxHandlerError>>`；
   - `OutboxDispatcher` 端口：`register_handler(Arc<dyn OutboxHandler>)`、`dispatch_once() -> OutboxFuture<Result<OutboxDispatchReport, OutboxError>>`；
   - `OutboxDispatchReport { dispatched, retried, dead_lettered, ignored }` 与 `processed()`。
2. `DefaultOutboxDispatcher` 持有 `Arc<dyn OutboxRepository>`、`OutboxSettings`、`Arc<dyn Clock>`、`Arc<dyn TelemetrySink>` 与 `RwLock<Vec<Arc<dyn OutboxHandler>>>`；`dispatch_once` 按 `clock.now_ms()` 读取一批 due 事件并顺序处理：
   - 无匹配 handler：`mark_dispatched` + warn + `outbox.unknown_topic` 计数 + `ignored++`（不阻塞队列）；
   - 有匹配 handler：按注册顺序依次调用；全部成功 → `mark_dispatched` + `outbox.dispatched` + `dispatched++`；任一失败停止后续 handler 并记录失败；
   - 失败：`attempts = event.attempts + 1`；若 `attempts >= max_attempts` → `mark_dead` + `outbox.dead` + `dead_lettered++`；否则 `delay = min(retry_base_delay_ms * 2^(attempts-1), retry_max_delay_ms)` → `mark_retry(id, attempts, now + delay, message)` + `outbox.retried` + `retried++`。
3. 投递语义为 **at-least-once**：处理器必须幂等；崩溃在“处理成功但未标记已投递”窗口会重投；多处理器时失败重试会再次调用此前已成功的处理器。未知 topic 不补投历史事件。
4. `OutboxHandlerError` 截断到 512 字符并把控制字符替换为空格；日志/遥测只记录 topic、event id、handler 名与错误摘要，不记录 payload/配置值。
5. `run_outbox_worker(dispatcher, poll_interval_ms, shutdown)` 启动即执行一轮，随后按固定间隔轮询；单轮错误仅记录告警不退出；关闭信号到达后退出。

### 3. 配置变更通知与装配

1. `ConfigChangeNotifier` 持有 `tokio::sync::broadcast::Sender<OutboxEvent>`（容量 64），实现 `OutboxHandler` 处理 `config.changed`：向订阅者广播事件；无订阅者时忽略发送错误并返回成功。
2. `CoreService` 构造唯一 `ConfigChangeNotifier` 与 `Arc<dyn OutboxDispatcher>`（默认 handler 为 notifier），暴露：
   - `subscribe_config_changes() -> broadcast::Receiver<OutboxEvent>`；
   - `dispatch_outbox_once() -> Result<OutboxDispatchReport, OutboxError>`；
   - `outbox_dispatcher() -> Arc<dyn OutboxDispatcher>`；
   - `register_outbox_handler(handler)`（扩展/测试可注册更多幂等 handler）。
3. `CoreInitError` 增加 `Outbox(#[from] OutboxError)`；`OutboxSettings` 校验失败会阻止服务启动。
4. CLI `serve` 在 `outbox.enabled=true` 时启动 `run_outbox_worker`，与 Cron worker 共享关闭信号并在服务退出时等待收尾。

### 4. 配置

新增 6 条 `outbox.*` 配置（配置总数 112 → 118），进入 `seeds/outbox.rs`、`HarnessSettings.outbox` 与 `RuntimeConfig`：

| 键 | 类型 | 默认 | 范围/约束 |
|---|---|---|---|
| `outbox.enabled` | boolean | `true` | — |
| `outbox.poll_interval_ms` | duration_ms | `1000` | 100..=60000 |
| `outbox.batch_size` | integer | `32` | 1..=500 |
| `outbox.max_attempts` | integer | `5` | 1..=20 |
| `outbox.retry_base_delay_ms` | duration_ms | `500` | 50..=60000 |
| `outbox.retry_max_delay_ms` | duration_ms | `30000` | 1000..=600000，且 ≥ base |

内置工具保持 47；对外协议 DTO/schema 不变，`PROTOCOL_VERSION` 保持 `2026-12-28.1`；不新增依赖。

## 测试与验收

- 白盒 `src/testing/outbox.rs`：退避公式与封顶、设置范围与 base<=max、错误摘要截断/控制字符清理、报告汇总。
- `tests/outbox_dispatcher.rs`：CoreService `config.set` → `dispatch_outbox_once` → 订阅者收到 `config.changed` 且状态转为 dispatched；失败重试退避与 dead-letter；多 handler 顺序投递；未知 topic 告警标记；worker 启动投递与关闭退出；`outbox.*` 配置默认/覆盖/非法值/跨字段校验。
- `tests/persistence_ddd.rs`：更新 Outbox 新接口并断言新列默认值与 dispatched 状态。
- 回归：全量测试、`cargo xtask check` 与 `git diff --check` 通过。

## 后果与风险

- 收益：Outbox 从“只写不读”变为持久、可重试、可观测的投递闭环；配置变更可被 Core/宿主订阅；崩溃后可继续投递；死信与错误摘要便于诊断且不泄漏完整 payload。
- 风险/约束：at-least-once 要求 handler 幂等；多 handler 部分成功后重试会重复调用已完成 handler；`ConfigChangeNotifier` 无状态重复广播无害；未知 topic 直接标记处理，若未来新增 handler 不会补投历史未知事件；busy 订阅者（`Lagged`）需重新解析配置。
- 边界：不实现 `UnitOfWork` 重构、Projection 重建、迁移升级矩阵/备份导出、外部消息代理与 RPC 推送；这些保留为 H5/后续任务。
