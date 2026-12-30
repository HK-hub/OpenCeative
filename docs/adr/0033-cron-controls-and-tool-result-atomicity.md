# ADR-0033：Cron 暂停/恢复与工具结果事件原子性

- 状态：已接受（2026-12-30）
- 调研：`docs/research/20261230-cron-controls-and-tool-result-atomicity.md`
- 设计：`docs/design/harness/24-Cron控制与工具结果原子性.md`

## 决策

1. `CronStatus` 增加 `Paused`（`status="paused"`）；`CronRepository` 新增条件更新 `pause_schedule`/`resume_schedule`；`CronScheduler` 新增 `pause`/`resume`（幂等、终态拒绝、恢复重算 next 并校验过期）。
2. 新增工具 `cron_pause`/`cron_resume` 与 RPC `cron.pause`/`cron.resume`（`CronControlParams` → `CronScheduleResult`）；Cron DTO 纳入协议 schema；`PROTOCOL_VERSION` 保持 `0.1.0`。
3. 移除 `ToolExecutor` 对 `ToolCallCompleted` 的写入；由 `tool_step` 在单个 UnitOfWork 中原子提交工具结果消息、`ToolCallCompleted` 事件与 RunSnapshot；`ToolCallStarted`/审批事件保留在执行器即时写入。
4. 不新增依赖、数据库列或配置种子。

## 不变式与后果

- 暂停任务不进入 `list_due_schedules`/`next_scheduled_at_ms`/活跃配额；恢复后从当前时钟重算下一次触发，过期任务拒绝恢复；并发状态竞争通过条件更新 + 重读保证幂等或明确 `InvalidState`。
- 工具结果消息、`ToolCallCompleted` 事件、RunSnapshot 三者要么全部提交要么全部回滚；提交失败时 turn 以 `store_error` 失败并记录 `TurnFailed`，不会出现“有完成事件但无工具结果”。
- 已同步 `docs/design/harness/README.md`、`docs/adr/README.md` 与 `docs/standards/agent-verified-components.md`。
