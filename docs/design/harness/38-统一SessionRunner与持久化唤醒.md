# 38 统一 SessionRunner 与持久化唤醒

- 状态：已实施并验证（2026-12-31，方案 A；Default 模式无选项工具，按规则记录后采用推荐方案）
- 关联调研：`docs/research/20261231-unified-session-runner.md`
- 关联 ADR：`docs/adr/0047-unified-session-runner.md`
- 覆盖范围：`oc-core::domain::repositories`（WakeSource/仓储端口）、SQLite baseline/实体/Mapper/仓储、`harness::session_runner`、Inbox/Background/Subagent/Team/Question/Cron 组合与测试。

## 1. 目标与非目标

### 1.1 目标

1. 建立唯一的会话调度入口 `SessionRunner`：`try_start` 是唯一 turn 许可入口，`request_wake` 是唯一唤醒入口，取代 `DefaultInboxDispatcher` 与 `OuterPolicyBus`。
2. 每会话至多一个 worker、一个活动 turn；同一 busy period 内合并重复唤醒，消除“每次唤醒一个 `tokio::spawn` 任务”的无界任务模型。
3. 新增持久化 `session_wakeups` doorbell（按会话 + 来源唯一），在消息/Inbox 写入的同一 UoW 内标记；启动时 `recover_pending` 扫描欠 drain 的会话并重新 kick。
4. 保持现有 busy 契约：Inbox/Team 等待空闲后 drain；Background/Subagent/QuestionResume 忙碌时只注入消息由活动 turn 读取；Cron 保持直接 `SkippedBusy`。
5. 统一指标与来源：`WakeSource` 进入领域值对象，`wake.*` 指标由 runner 统一上报；`settings/provider/hooks/clock` 通过 runner 端口暴露，各子系统不再持有调度器实现。

### 1.2 非目标

- 完整事件溯源 Session Log/`deriveMessages` 重写。
- 流式模型与工具并发执行。
- 跨进程分布式 session runner；本轮仍为单 Core 进程内每会话串行，Cron/Outbox 多进程 worker 租约保持独立。
- Team 子会话 worker 的长期轮询机制重构；本轮只统一 lead 邮箱投递到 runner wake。
- 新增配置项；`session_wakeups` 为内部运行时表，不暴露给客户端。

## 2. 当前差距

- `DefaultInboxDispatcher` 与 `OuterPolicyBus::request_wake` 各自维护唤醒与任务生命周期；前者等待空闲后 drain Inbox，后者忙碌即丢弃 wake 且每次创建新任务。
- Background/Subagent/Team/QuestionResume 没有统一的持久化“欠一次 drain”记录；崩溃后只能依赖子系统各自补投。
- `OuterPolicyBus` 同时承担许可、Provider/Hook/设置访问与执行；Inbox 又通过 `Harness` 直接获取这些端口，职责边界不一致。
- Team 投递另起 `deliver_lead_messages` 循环直接执行 turn，进一步分散调度语义。

## 3. 目标架构与依赖方向

```text
producer (Inbox / Background / Subagent / Team / Question)
  └─ UoW: 写消息或 Inbox 项 + repos.session_runner.mark_wake(session, source, now)
       └─ session_runner.request_wake(session, source)  // kick + 幂等兜底 mark
            └─ DefaultSessionRunner（每会话唯一 worker + 持久 doorbell）
                 ├─ list/take session_wakeups
                 ├─ 读取 session/settings/inbox 状态
                 ├─ SessionRunner::try_start → SessionTurnPermit（TurnRegistry 单活）
                 ├─ run_inbox / run_injected（复用 AgentLoopFactory）
                 └─ drain 后重查 doorbell / Inbox，空闲退出等待下一次 kick

Cron ── SessionRunner::try_start(Cron) → SessionTurnPermit（一次性直接许可）
```

- `domain/repositories/session_runner.rs` 定义 `WakeSource`、`SessionRunnerRepository` 与 `mark/list/take` 契约，不依赖 Harness。
- `harness/session_runner/` 定义 `SessionRunner` 端口、`DefaultSessionRunner`、`SessionTurnPermit` 与 drain 算法；只通过端口访问仓储、设置、Scope、遥测、时钟与 Loop 工厂。
- `harness/inbox/service/`、`background/notification.rs`、`subagent/notification.rs`、`team/delivery.rs`、`question/broker/resolve.rs`、`cron/scheduler/execution.rs` 依赖 `SessionRunner` 端口；`InboxService` 不再依赖 `SessionInboxDispatcher`。
- `CoreService`/`Harness` 在组合根装配唯一 `Arc<dyn SessionRunner>` 并注入各子系统。

## 4. 端口与数据结构

### 4.1 `WakeSource`（领域值对象）

```rust
pub enum WakeSource {
    Inbox,
    Background,
    Subagent,
    Team,
    Cron,
    QuestionResume,
}
```

- `as_str/parse` 使用稳定字符串：`inbox/background/subagent/team/cron/question_resume`。
- `waits_for_idle()`：`Inbox`、`Team` 为 `true`；`Background`、`Subagent`、`QuestionResume`、`Cron` 为 `false`。
- `priority()` 用于同批多来源选择遥测属性：`QuestionResume > Inbox > Team > Background > Subagent > Cron`（同批实际 turn 会读取全部已注入消息）。

### 4.2 `SessionRunnerRepository`

```rust
pub trait SessionRunnerRepository: Send + Sync {
    fn mark_wake(&self, session_id: &str, source: WakeSource, now_ms: u64)
        -> RepoFuture<'_, Result<(), StoreError>>;
    fn list_wakes(&self, session_id: &str)
        -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>>;
    fn take_wakes(&self, session_id: &str)
        -> RepoFuture<'_, Result<Vec<WakeSource>, StoreError>>;
    fn list_wake_sessions(&self)
        -> RepoFuture<'_, Result<Vec<String>, StoreError>>;
}
```

- `mark_wake` 幂等 upsert；`take_wakes` 在同一数据库事务内读取并删除；`list_wake_sessions` 返回存在未处理 doorbell 的会话。
- 表 `session_wakeups`：
  - `session_id TEXT NOT NULL`（联合主键，外键 `sessions.id ON DELETE CASCADE`）
  - `source TEXT NOT NULL`（联合主键，稳定枚举字符串）
  - `created_at_ms INTEGER NOT NULL`（UTC Unix 毫秒）

### 4.3 `SessionRunner` 端口

```rust
pub type SessionRunnerFuture<'a, T> =
    Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait SessionRunner: Send + Sync {
    fn settings(&self) -> &Arc<dyn SettingsProvider>;
    fn provider(&self) -> &Arc<dyn ChatProvider>;
    fn hooks(&self) -> &Arc<HookRegistry>;
    fn clock(&self) -> &Arc<dyn Clock>;
    fn request_wake(&self, session_id: &str, source: WakeSource);
    fn try_start(&self, session_id: &str, source: WakeSource)
        -> Result<Option<SessionTurnPermit>, HarnessError>;
    fn wait_idle<'a>(&'a self, session_id: &'a str)
        -> SessionRunnerFuture<'a, ()>;
    fn recover_pending(&self)
        -> SessionRunnerFuture<'_, Result<SessionRecoveryReport, HarnessError>>;
}
```

- `request_wake`：异步幂等 `mark_wake` 后 kick 会话 worker；调用方在 UoW 内已写入时作为兜底，重复写无副作用。
- `try_start`：委托 `TurnRegistry::try_start`，记录 `wake.started`/`wake.skipped_busy`；供 Cron 与 runner drain 使用。
- `SessionTurnPermit`：持有 `AgentLoopFactory`、`TurnGuard`、取消令牌、来源与会话 ID；只暴露 `run_injected`/`run_inbox`，析构释放许可并上报 `wake.completed`/`wake.failed`。
- `recover_pending`：扫描 `session_wakeups` 与 pending Inbox 会话（补齐 Inbox doorbell），逐一 kick，返回恢复会话列表；不直接绕过 `require_controller`/暂停状态执行模型。

### 4.4 `DefaultSessionRunner`

- 依赖：`AgentLoopFactory`、`TurnRegistry`、`Repositories`、`SessionSettingsResolver`、`TelemetrySink`、`Clock`。
- 状态：`Mutex<HashMap<session_id, Arc<SessionState>>>`；每会话状态仅含 `Notify`。worker 首次唤醒时创建，退出/关闭时清理。
- 关闭：`shutdown` watch 置 `true`，worker 在等待与 `wait_idle` 处可取消并退出；提供测试/运行时显式关闭入口。

## 5. 核心 drain 算法

```text
on request_wake(session, source):
  spawn mark_wake(idempotent) + ensure_worker + notify

worker loop:
  wait notify or shutdown
  while not shutdown:
    if !drain_step(session).await { break }

drain_step(session):
  1. 读取 session + 生效 settings；读取 wakes = doorbell.list_wakes(session)
  2. inbox_ready = 未暂停 && 满足 require_controller && select_idle_batch 非空
     injected = wakes 中非 Inbox 来源
     若 !inbox_ready 且 injected 为空：清空残留 doorbell 并返回 false
  3. choose source = inbox_ready ? Inbox : injected 中优先级最高来源
     must_wait_idle = inbox_ready || injected.any(WakeSource::waits_for_idle)
  4. permit = try_start(session, source)
     若 None（会话忙）：
       - must_wait_idle：等待 TurnRegistry idle（可被 shutdown 取消）后返回 true 重新评估
       - 否则：take_wakes 清空本次非等待型唤醒并返回 false（沿用忙碌注入语义）
     若 Some(permit)：
       - take_wakes 清空当前 doorbell（新到达的唤醒会再次写入）
       - inbox_ready ? permit.run_inbox() : permit.run_injected()
       - 成功返回 true（继续 drain）；失败记录并以 false 结束本轮 busy period
```

### 5.1 busy 契约

| 来源 | 空闲 | 忙碌 | 说明 |
|---|---|---|---|
| Inbox | 取批次运行 | 等待空闲后重新评估并 drain | 与旧 `DefaultInboxDispatcher` 等价，但由统一 runner 执行 |
| Team | 注入+运行 | 等待空闲后运行 | 保持 lead 邮箱投递必须被处理的既有行为 |
| Background | 注入+运行 | 不开启新 turn，清 doorbell；消息由活动 turn 读取 | 保持既有“忙碌仅注入”契约，避免重复 turn |
| Subagent | 注入+运行 | 同上 | 同上 |
| QuestionResume | 注入+运行 | 忙碌时清 doorbell；tool_result 已持久化 | 保持旧 `request_wake` 行为；问题恢复配对不受影响 |
| Cron | 直接 permit 运行 | `SkippedBusy` 记录，不排队 | 调度器需知道跳过/成功状态，保持原有语义 |

## 6. 事务、原子性与持久化

1. **首要不变量**：doorbell 必须与触发工作同事务写入。Inbox 入队/steer/send_now/resume、后台/子代理通知消息、Team claim+prompt 消息、QuestionRecovered tool_result 均在 UoW 内调用 `repos.session_runner.mark_wake(...)`；UoW 失败时两者一起回滚。
2. **`request_wake` 兜底**：异步幂等写入 doorbell 后再 kick，防止新调用方遗漏；不会替代 UoW 内持久化。
3. **启动恢复**：`CoreService::recover_pending_wakes()` 委托 `SessionRunner::recover_pending()`；CLI `serve` 启动恢复阶段调用并打印恢复会话数。Pending Inbox 在 `require_controller=true` 时不会自动调用模型，仍等待 controller claim。
4. **SQLite 约束**：新表纳入单一 baseline；外键级联删除会话时清理 doorbell；全部时间字段 UTC Unix 毫秒；`take_wakes` 单事务读取+删除。
5. **无内部兼容**：删除 `DefaultInboxDispatcher`、`SessionInboxDispatcher`、`OuterPolicyBus` 与旧 `outer_policy::bus`；不保留转发层/旧字段。

## 7. 安全、并发与容错

- `TurnRegistry` 仍是唯一每会话单活互斥；runner worker 只是排队/调度，不直接构造无 guard 的 turn。
- worker 内 `std::sync::Mutex` 只做短临界区（读取/插入 state），不在 `.await` 跨锁；`Notify` 负责合并通知。
- `wait_idle` 与 `shutdown` 通过 `tokio::select!` 组合，关闭时无孤儿任务。
- 失败 turn 结束当前 drain；期间新 kick 的 `Notify` permit 会触发下一次循环，不会紧循环重试失败 Inbox（且失败会按既有策略暂停 Inbox）。
- 安全边界不变：不改变审批、策略、沙箱、工具白名单；doorbell 只存会话 ID、来源、时间，不含消息正文或密钥。
- 可观测：统一 `wake.started`/`wake.skipped_busy`/`wake.completed`/`wake.failed` 指标，`source` 为低基数属性；恢复会话数量在启动日志输出。

## 8. 影响矩阵

| 区域 | 变更 |
|---|---|
| `domain/repositories/session_runner.rs`、`registry.rs`、`mod.rs` | 新增 `WakeSource`/`SessionRunnerRepository`，`Repositories.session_runner` |
| `infrastructure/persistence/entities/session_wakeup.rs`、`mappers/session_runner.rs`、`repositories/session_runner.rs`、`migrations/baseline/session_runner.rs` | baseline 新表、实体、Mapper、SQLite 仓储与装配 |
| `harness/session_runner/*` | 新端口、permit、worker/drain 实现 |
| `harness/driver/outer_policy/*` | 删除 bus，仅保留 Goal/Inbox 让出逻辑迁移为 `driver/continuation.rs` |
| `harness/inbox/*` | 删除 dispatcher/`SessionInboxDispatcher`；服务依赖 `SessionRunner`，命令 UoW 写 Inbox doorbell |
| `harness/background/notification.rs`、`subagent/notification.rs`、`team/{runtime,delivery}.rs`、`question/broker/resolve.rs`、`cron/scheduler/execution.rs`、`cron/runtime.rs` | 改用 `SessionRunner` 端口；Team 投递改 claim+append+doorbell+kick；Question 恢复 UoW 写 wake |
| `harness/assembly/{harness,tools,parts}.rs` | 装配唯一 `DefaultSessionRunner`，替换 `OuterPolicyBus` 注入 |
| `rpc/service.rs`、`rpc/handlers/question.rs`、`crates/oc-cli/src/main.rs` | InboxService 注入 runner；`recover_pending_wakes` 启动恢复 |
| `harness/mod.rs`、`harness/driver/mod.rs` | 导出 `SessionRunner`/`SessionTurnPermit`/`WakeSource`；移除 `OuterPolicyBus`/`SessionInboxDispatcher` |
| 测试 | `outer_policy_bus.rs` 迁移为 `session_runner.rs`；新增 doorbell 仓储、持久恢复、busy 合并、Team/Inbox 集成回归 |
| 协议/Schema/配置 | 无变更；`PROTOCOL_VERSION` 保持 `0.1.0`，不新增配置键 |

## 9. 测试与验收

1. `tests/session_runner.rs`：
   - `try_start` 单活许可与释放、`wait_idle`；
   - 忙碌时 Background/Subagent/QuestionResume 不并发开启 turn，doorbell 被清空；
   - Inbox/Team 忙碌时等待空闲后 drain；
   - 重启后 `recover_pending` 从 `session_wakeups` 恢复并执行注入 turn。
2. `tests/session_wakeups.rs`（或 `persistence_ddd.rs` 扩展）：
   - `mark_wake` 幂等；`list_wakes` 稳定排序；`take_wakes` 原子清空；`list_wake_sessions`；
   - 会话删除级联清理；全新数据库建库包含 `session_wakeups`。
3. 既有回归：
   - `session_inbox*`（入队/steer/重排/立即发送/暂停恢复/重启等待 controller）；
   - `background_delivery`、`background_persistence`、`subagent_background`、`subagent*`；
   - `team_coordination`、`team_protocol_*`、`team_approval*`；
   - `cron_scheduler`、`cron_worker`、`question_recovery`、`goal_continuation`、`goal_limits`；
   - `harness_recovery`、`concurrency_stress`、`ipc_backpressure`。
4. 门禁：`cargo fmt --all`、workspace Clippy、workspace tests、`cargo xtask schema --check`、`cargo xtask check` 全部通过。
